//! `gx-core::control::sba`: Sba: the state-based action loop (CR 704).
//!
//! Design: [09-sba.md](../../../../docs/hld/09-sba.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [703, 704](../../../../docs/rules/703-704-turn-and-state-based-actions.md).
//!
//! One `Sba` frame is one pass (09 "Flow"):
//!
//! 1. **Gather** ([`check`], called by `control::priority`'s SBA hook): pull
//!    `sba_cand`; a zero summary is no action, one compare (09 "Cost"). Else
//!    every SBA check's candidates are copied, all from one state, into a new
//!    `Sba` frame's bitsets (CR 704.3, D21): one `FramePush`.
//! 2. **Choose**: each open 704.5j legend group's controller, in APNAP order
//!    from the active seat, keeps one; the frame poses that `Choose` decision
//!    itself and the kept slot's bit is cleared (CR 704.5j, 101.4).
//! 3. **Propose**: every pending action becomes one event, and the whole set
//!    goes to `act` as one event batch under 03's four phases (CR 704.3,
//!    603.10a; D4, D21): the 903.9a clears of the offered commanders, one
//!    `SbaChecked` when a seat drew from an empty library (704.5b), 704.5n,
//!    704.5p and 704.5q's rows for every candidate (a slot that also moves
//!    included, so a replaced destroy still loses its counters), then one
//!    move per slot in check then slot order: a plain move (704.5d, 704.5f,
//!    704.5i, 704.5j) or a destroy (704.5g, 704.5h), then one `SeatLeaves`
//!    for the losing seats (704.5a to 704.5c, 704.6c). One `DeathtouchSeen`
//!    per candidate of 704.5h's mark goes before the moves.
//! 4. **Leave**: on the frame's next entry, the seats whose left flag the
//!    batch set (never the staged list: a replacement may drop a
//!    `SeatLeaves`) get the rest of their departure (800.4a) and, when one
//!    seat remains, `GameOver`, as a second batch (`leave::tail_batch`).
//! 5. **Done**: the frame pops. After a pass that performed anything the
//!    `Priority` frame runs CR 117.5's loop again, which gathers again, until
//!    a pass performs nothing (704.3); then [`QUIET`] lets the trigger hook run.
//!
//! The pending actions are bits in the store, so a fork or blob at the
//! legend choice, or at a replacement choice inside `act` (a `Replace` frame
//! above this one), resumes the same pass (D2).

use core::mem::offset_of;

use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d09_sba::SbaFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::{self, OBJ_BUILT, OBJ_CHECKS, SEAT_CHECKS, SeatCheck, counter, obj};

mod protector;
mod rows;
mod siege;

use self::rows::{Rows, from_elsewhere, has, losers, put_bit, stays, word_has};
pub use self::rows::{bits, forget_left};
use super::size::frame_size;
use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::act::{self, ActError, Acted};
use crate::legal::{Sink, arg_of, class, class_of, code};

const H: usize = FrameHeader::SIZE;
const STEP: usize = offset_of!(SbaFrame, step);
const CHOICE: usize = offset_of!(SbaFrame, choice);
const SEAT: usize = offset_of!(SbaFrame, seat);
/// The object bitsets start after the 16-byte head (09-sba-frame-map).
const SETS: usize = SbaFrame::SIZE;
const PRIORITY_FLAGS: usize = offset_of!(FramePriority, flags);

/// Largest slot set, in bytes (S/8 at eight seats).
const MAX_SET: usize = gx_state::store::n8::S / 8;
/// Largest frame body after the header, with room for a protector choice tail.
const MAX_BODY: usize =
    SbaFrame::SIZE - H + OBJ_CHECKS * MAX_SET + SEAT_CHECKS + 8 + protector::TAIL_BYTES;

/// The `Priority` frame `flags` bit the `Sba` frame sets when its pass
/// performed nothing (CR 704.3: the loop is done), so the next run of the
/// SBA hook lets the trigger hook run instead of gathering the same state.
pub const QUIET: u8 = 0x80;

/// The frame's `step` byte (09-sba-frame: gather, choose, propose, done).
pub mod stage {
    /// Legend choices (704.5j).
    pub const CHOOSE: u8 = 1;
    /// The batch is proposed.
    pub const PROPOSE: u8 = 2;
    /// The batch went to `act`; the frame pops.
    pub const DONE: u8 = 3;
    /// The batch waited on a replacement choice and every row was then
    /// dropped: the pass performed nothing (CR 704.3); the frame pops quiet.
    pub const DROPPED: u8 = 4;
    /// The batch held `SeatLeaves`: the next entry stages the departure
    /// tail of the seats that left (800.4a).
    pub const LEAVE: u8 = 5;
    /// The departure tail went to `act`; the frame pops.
    pub const TAIL: u8 = 6;
}

/// Seat checks whose seats lose the game (CR 704.5a, 704.5b, 704.5c, 704.6c).
const LOSSES: [SeatCheck; 4] = [
    SeatCheck::Life,
    SeatCheck::DrewEmpty,
    SeatCheck::Poison,
    SeatCheck::CommanderDamage,
];

/// Gathers (09 "Pass", gather): pulls `sba_cand` and, when any SBA check has
/// a candidate among the live seats and slots, pushes an `Sba` frame holding
/// every candidate. Returns whether it pushed.
pub fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    // CR 613.1b: the store controller follows layer 2 before the check.
    super::follow::sync(cx)?;
    let live = cx.live_mask();
    let s = cx.g.regions().slots.len();
    let sb = s / 8;
    let len = frame_size(FrameKind::Sba, s, 0) - H;
    let mut any = false;
    // The body is zeroed only once a candidate exists: most passes have
    // none, and the buffer is sized for the largest layout.
    let (mut body, summary) = {
        let env = &mut *cx.env;
        let cand = sba_cand::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
            .map_err(super::derive_error)?;
        let summary = cand.summary();
        if summary == 0 {
            return Ok(false);
        }
        let mut body = [0u8; MAX_BODY];
        for c in 0..OBJ_CHECKS {
            let at = SETS - H + c * sb;
            if let (Some(dst), true) = (body.get_mut(at..at + sb), OBJ_BUILT & (1 << c) != 0) {
                let src = cand.slots(c);
                dst.copy_from_slice(src.get(..sb).ok_or(StepError::Derive)?);
                if (protector::MASK | siege::MASK) & (1 << c) == 0 {
                    any |= src.iter().any(|&b| b != 0);
                }
            }
        }
        for chk in LOSSES {
            let m = cand.seats(chk) & live;
            if let Some(b) = body.get_mut(SETS - H + OBJ_CHECKS * sb + chk as usize) {
                *b = m;
            }
            any |= m != 0;
        }
        (body, summary)
    };
    if summary & siege::MASK != 0 {
        any |= siege::filter_triggered(cx.g, &mut body, sb);
    }
    let n_prot = if summary & protector::MASK != 0 {
        protector::filter_attacked(cx.g, &mut body, sb);
        let hi = usize::from(*cx.g.regions().slot_high);
        let n = protector::fill_tail(&mut body, sb, hi, len);
        any |= n > 0;
        n
    } else {
        0
    };
    if !any {
        return Ok(false);
    }
    if let Some(b) = body.get_mut(STEP - H) {
        *b = stage::CHOOSE;
    }
    if n_prot == 0 {
        let body = body.get(..len).ok_or(StepError::Derive)?;
        cx.push(FrameKind::Sba, 0, body)?;
    } else {
        let total = H + len + (n_prot * 4).next_multiple_of(8);
        let body = body.get(..total - H).ok_or(StepError::Derive)?;
        cx.push_sized(FrameKind::Sba, total, 0, 0, body)?;
    }
    Ok(true)
}

/// The `Sba` frame's handler (09 "Pass": choose, propose, done).
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    match cx.read(at + STEP, 1) as u8 {
        stage::CHOOSE => match regather(cx, f).and_then(|()| open_legend(cx, f))? {
            Some((seat, _)) => {
                cx.set(at + CHOICE, 1, obj::LEGEND as u64)?;
                cx.set(at + SEAT, 1, seat as u64)?;
                Ok(Flow::Decide(Ask {
                    seat,
                    answerer: seat,
                    kind: DecisionKind::Choose,
                }))
            }
            None => match protector::open(cx, f)? {
                Some(o) => {
                    cx.set(at + CHOICE, 1, o.chk as u64)?;
                    cx.set(at + SEAT, 1, o.seat as u64)?;
                    Ok(Flow::Decide(Ask {
                        seat: o.seat,
                        answerer: o.seat,
                        kind: DecisionKind::Choose,
                    }))
                }
                None => match super::commander::open_return(cx, f) {
                    // 704.6d, 903.9a: each owner, APNAP, decides each commander.
                    Some((seat, _)) => {
                        cx.set(at + CHOICE, 1, obj::COMMANDER_RETURN as u64)?;
                        cx.set(at + SEAT, 1, seat as u64)?;
                        Ok(Flow::Decide(Ask {
                            seat,
                            answerer: seat,
                            kind: DecisionKind::Choose,
                        }))
                    }
                    None => {
                        cx.set(at + STEP, 1, stage::PROPOSE as u64)?;
                        Ok(Flow::Continue)
                    }
                },
            },
        },
        stage::PROPOSE => propose(cx, f),
        stage::LEAVE => depart(cx, f),
        stage::DROPPED => finish(cx, false),
        _ => finish(cx, true),
    }
}

/// Tells the `Sba` frame below a `Replace` frame that just finished how its
/// pass ended (REVIEW-main-1b83484 F1): a batch that waited on a choice and
/// then had every row dropped performed nothing, so the frame pops quiet
/// and the 117.5 loop ends (CR 704.3) instead of gathering the same state.
/// Any other frame, or a batch that emitted or waits again, is left as is.
pub fn resumed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    acted: Acted,
) -> Result<(), StepError> {
    if !matches!(acted, Acted::Done { emitted: 0, .. }) {
        return Ok(());
    }
    match cx.top() {
        Some(f)
            if f.kind == FrameKind::Sba
                && matches!(
                    cx.read(f.at as usize + STEP, 1) as u8,
                    stage::DONE | stage::LEAVE
                ) =>
        {
            cx.set(f.at as usize + STEP, 1, u64::from(stage::DROPPED))
        }
        _ => Ok(()),
    }
}

/// Pops the frame. A pass that performed nothing marks the `Priority` frame
/// below [`QUIET`] (CR 704.3: no more SBA passes until something changes);
/// one that performed an action tells a cleanup `Step` frame below (514.3a).
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    performed: bool,
) -> Result<Flow, StepError> {
    cx.pop()?;
    match cx.top() {
        Some(p) if !performed && p.kind == FrameKind::Priority => {
            let fl = cx.read(p.at as usize + PRIORITY_FLAGS, 1) as u8;
            cx.set(p.at as usize + PRIORITY_FLAGS, 1, (fl | QUIET) as u64)?;
        }
        // CR 514.3a: the cleanup learns that its pass performed an action.
        Some(s) if performed && s.kind == FrameKind::Step => super::step::sba_performed(cx, s)?,
        _ => {}
    }
    Ok(Flow::Continue)
}

/// Words of the largest slot set.
const MAX_WORDS: usize = MAX_SET.div_ceil(8);

/// The frame's slot set of object check `c`, read in place.
fn obj_set(frames: &[u8], f: FrameRef, sb: usize, c: usize) -> &[u8] {
    let at = f.at as usize + SETS + c * sb;
    frames.get(at..at + sb).unwrap_or(&[])
}

/// The frame's seat masks (one byte per seat check).
fn seat_masks<G: EmitStore>(g: &mut G, f: FrameRef) -> [u8; SEAT_CHECKS] {
    let r = g.regions();
    let at = f.at as usize + SETS + OBJ_CHECKS * (r.slots.len() / 8);
    let mut m = [0; SEAT_CHECKS];
    if let Some(src) = r.frames.get(at..at + SEAT_CHECKS) {
        m.copy_from_slice(src);
    }
    m
}

/// A legend group's (name, controller) key (09-legend-group).
type LegendKey = (u32, u8);

/// Decided groups `open_legend` remembers in one pass; past this it falls
/// back to a scan per candidate.
const KEPT: usize = 32;

/// The open legend group (CR 704.5j): the first, in APNAP order from the
/// active seat and then by slot, whose members are all still pending (a
/// decided group has its kept member's bit cleared). Its (seat, key).
fn open_legend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<(u8, LegendKey)>, StepError> {
    // Only the 704.5j set is copied, not the frame: `facts` borrows the store.
    let mut set = [0u8; MAX_SET];
    {
        let r = cx.g.regions();
        let src = obj_set(r.frames, f, r.slots.len() / 8, obj::LEGEND);
        if src.iter().all(|&b| b == 0) {
            return Ok(None);
        }
        if let Some(dst) = set.get_mut(..src.len()) {
            dst.copy_from_slice(src);
        }
    }
    let set = set.as_slice();
    cx.pull(ViewId::Chars)?;
    let live = cx.live_mask();
    let n = cx.seats();
    let facts = cx.g.facts();
    let v = cx.d.view();
    let key = |si: usize| sba_cand::legend_key(&facts, &v, si);
    // A group is decided when a member is no longer pending (the kept one):
    // collect those keys once, so the walk is O(S), not S squared (W4B-7
    // item 7).
    let s = facts.slots.len();
    let (mut kept, mut nk, mut overflow) = ([(0u32, 0u8); KEPT], 0usize, false);
    for k in (0..s).filter(|&y| !has(set, y)).filter_map(key) {
        match kept.get_mut(nk) {
            Some(x) => {
                *x = k;
                nk += 1;
            }
            None => overflow = true,
        }
    }
    let decided = |k: LegendKey| {
        if overflow {
            (0..s).any(|y| !has(set, y) && key(y) == Some(k))
        } else {
            kept.get(..nk).is_some_and(|x| x.contains(&k))
        }
    };
    for seat in super::priority::apnap(facts.active, live, n) {
        for si in (0..s).filter(|&si| has(set, si)) {
            let Some(k) = key(si).filter(|k| k.1 == seat) else {
                continue;
            };
            if !decided(k) {
                return Ok(Some((seat, k)));
            }
        }
    }
    Ok(None)
}

/// CR 704.5j, 800.4a: a seat that left between the gather and now (a
/// concession at a choice) can have ended a control effect that handed a
/// pending legend back to its owner, so the legend's group key is not the
/// gather's. The store controller still holds the gather's (it follows
/// layer 2 only where SBAs are checked, `follow::sync`): each pending legend
/// whose layer-2 controller differs leaves the set, and the members of its
/// new group join it when that group has two or more, so the group is open
/// and its controller chooses. The store controller then follows whenever a
/// legend moved, even when the set is unchanged (two legends returned
/// together: REVIEW-422 F2), so this runs once per departure. A departure
/// can also take a member out of a group (it ceased or was exiled): a
/// pending legend left with no other of its name and controller leaves the
/// set, so no one-option choice is posed (F3).
fn regather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let (sb, hi, mut set) = {
        let r = cx.g.regions();
        let sb = r.slots.len() / 8;
        let src = obj_set(r.frames, f, sb, obj::LEGEND);
        if src.iter().all(|&b| b == 0) {
            return Ok(());
        }
        let mut set = [0u8; MAX_SET];
        if let Some(dst) = set.get_mut(..src.len()) {
            dst.copy_from_slice(src);
        }
        (sb, usize::from(*r.slot_high), set)
    };
    cx.pull(ViewId::Chars)?;
    let was = set;
    let mut moved = false;
    {
        let facts = cx.g.facts();
        let v = cx.d.view();
        let key = |si: usize| sba_cand::legend_key(&facts, &v, si);
        for si in bits(&was, hi) {
            let Some((s, k)) = facts.slots.get(si).zip(key(si)) else {
                continue;
            };
            let group = (0..hi).filter(|&y| key(y) == Some(k));
            let two = group.clone().nth(1).is_some();
            if s.controller() != k.1 {
                moved = true;
                put_bit(&mut set, si, false);
                group.for_each(|y| put_bit(&mut set, y, two));
            } else if !two {
                put_bit(&mut set, si, false);
            }
        }
    }
    if set != was {
        let base = f.at as usize + SETS + obj::LEGEND * sb;
        for (i, (now, then)) in set.chunks(8).zip(was.chunks(8)).enumerate().take(sb / 8) {
            if now != then {
                let w = now.iter().rev().fold(0u64, |a, &b| a << 8 | u64::from(b));
                cx.set(base + 8 * i, 8, w)?;
            }
        }
    }
    if moved {
        super::follow::sync(cx)
    } else {
        Ok(())
    }
}

/// The legend choice's legal list: `CHOOSE | slot` per member of the open
/// group, by slot (canonical order).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind != DecisionKind::Choose {
        return;
    }
    match choice(cx, f) {
        obj::COMMANDER_RETURN => return super::commander::enumerate(cx, f, sink),
        obj::PROTECTOR_NONE | obj::PROTECTOR_ILLEGAL => return protector::enumerate(cx, f, sink),
        _ => {}
    }
    let Ok(Some((_, k))) = open_legend(cx, f) else {
        return;
    };
    let facts = cx.g.facts();
    let v = cx.d.view();
    for si in 0..facts.slots.len() {
        if sba_cand::legend_key(&facts, &v, si) == Some(k)
            && !sink.push(code(class::CHOOSE, si as u32))
        {
            return;
        }
    }
}

/// Answers the legend choice: the kept slot must be a member of the open
/// group; its bit is cleared, so the rest of its group goes in the batch.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    match choice(cx, f) {
        obj::COMMANDER_RETURN => return super::commander::resume(cx, f, action),
        obj::PROTECTOR_NONE | obj::PROTECTOR_ILLEGAL => return protector::resume(cx, f, action),
        _ => {}
    }
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let x = arg_of(action) as usize;
    let (_, k) = open_legend(cx, f)?.ok_or(StepError::OutOfRange)?;
    let member = {
        let facts = cx.g.facts();
        let v = cx.d.view();
        sba_cand::legend_key(&facts, &v, x) == Some(k)
    };
    if !member {
        return Err(StepError::OutOfRange);
    }
    let sb = cx.g.regions().slots.len() / 8;
    let word = f.at as usize + SETS + obj::LEGEND * sb + (x / 64) * 8;
    let w = cx.read(word, 8) & !(1u64 << (x % 64));
    cx.set(word, 8, w)
}

/// The SBA check whose choice is open (the frame's `choice` byte).
fn choice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> usize {
    cx.read(f.at as usize + CHOICE, 1) as usize
}

/// What one pending object action proposes (09 "Pass", propose).
fn action_of(check: usize, owner: usize, n: usize) -> Option<(u32, Cause)> {
    let grave = pack_dest(zone::graveyard(owner), Pos::Top);
    match check {
        // 903.9a: the owner chose the command zone.
        obj::COMMANDER_RETURN => Some((pack_dest(zone::command(n), Pos::Top), Cause::Sba)),
        obj::TOKEN_GONE | obj::COPY_GONE => Some((pack_dest(zone::NONE, Pos::Top), Cause::Cease)),
        // 704.5m: an illegal or unattached Aura goes to the graveyard.
        obj::TOUGHNESS
        | obj::LOYALTY
        | obj::DEFENSE
        | obj::SIEGE_DEFENSE
        | obj::LEGEND
        | obj::AURA => Some((grave, Cause::Sba)),
        obj::LETHAL | obj::DEATHTOUCH => Some((grave, Cause::Destroy)),
        _ => None,
    }
}

/// The pass's batch (module doc, Propose), staged into `out`: the
/// bookkeeping rows first (the 903.9a `Undesignate` per owner of an offered
/// commander, read from the frame's decided mask `decided`, and
/// `SbaChecked`), then 704.5n, 704.5p and 704.5q's rows, then the moves, then
/// `SeatLeaves` for `losers`. Slots with no zone (a concession between the
/// choice and the batch), and slots in exile for a check that acts on the
/// battlefield (the departure exiled them), are skipped. Returns (rows, bookkeeping rows).
fn stage_rows<G: EmitStore>(
    g: &mut G,
    (v, prog): (&gx_view::derive::View<'_>, &dyn gx_view::derive::Program),
    f: FrameRef,
    seats: &[u8; SEAT_CHECKS],
    (decided, losers, live): (u16, u8, u8),
    out: &mut [Event],
) -> Result<(usize, usize), StepError> {
    let r = g.regions();
    let drew = seats
        .get(SeatCheck::DrewEmpty as usize)
        .copied()
        .unwrap_or(0);
    let kept = (0..r.n.min(8))
        .filter(|&s| decided >> (2 * s) & 3 != 0)
        .count()
        + usize::from(drew != 0);
    let mut rows = Rows { out, n: 0 };
    // 903.9a: the offered returns are cleared in the batch that answers
    // them (09 "Pass"), declined ones included, so none is offered again.
    for seat in 0..r.n.min(8) {
        let m = u32::from(decided >> (2 * seat) & 3);
        if m != 0 {
            rows.push(
                Event::new(K::Undesignate, 0)
                    .with_seat(seat as u8)
                    .with_c(u32::from(designation::CMDR_RETURN) | m << 8),
            )?;
        }
    }
    // 704.5b: every flag the check read is cleared, whether or not the
    // seat's `SeatLeaves` survives (09 "Data").
    if drew != 0 {
        rows.push(Event::new(K::SbaChecked, 0).with_a(u32::from(drew)))?;
    }
    let b = Board {
        slots: r.slots,
        spill: r.counter_spill,
        n: r.n,
        hi: usize::from(*r.slot_high),
    };
    let sb = b.slots.len() / 8;
    // CR 704.5h: the marks this check read are consumed in the same batch,
    // before the moves (a destroyed slot is stale after its move; a replaced
    // destroy keeps its creature with the mark clear either way).
    let seen = b.stage_seen(obj_set(r.frames, f, sb, obj::DEATHTOUCH_SEEN), &mut rows)?;
    let mut moved = [0u64; MAX_WORDS];
    let has_tail = protector::has_tail(f, b.slots.len());
    for leaving in [false, true] {
        // Checks not built yet have no candidates (`OBJ_BUILT`).
        for c in (0..OBJ_CHECKS)
            .filter(|&c| OBJ_BUILT & (1 << c) != 0 && protector::MASK & (1 << c) == 0)
        {
            if stays(c) != leaving {
                b.stage_check(c, obj_set(r.frames, f, sb, c), &mut moved, &mut rows)?;
            }
        }
        if has_tail {
            protector::stage(
                (r.slots, r.frames, r.n),
                (v, prog),
                (f, live, leaving),
                &mut moved,
                &mut rows,
            )?;
        }
    }
    if losers != 0 {
        rows.push(Event::new(K::SeatLeaves, 0).with_b(u32::from(losers)))?;
    }
    Ok((rows.n, kept + seen))
}

/// The store regions [`stage_rows`] reads per candidate.
struct Board<'a> {
    slots: &'a [Slot],
    spill: &'a [CounterCell],
    n: usize,
    hi: usize,
}

impl Board<'_> {
    /// Stages check `c`'s rows, one per candidate slot of `set` by slot
    /// (module doc, Propose). A slot that ceased since the gather (its
    /// owner left while a choice was open: 13 "Leave"), that the departure
    /// exiled from the battlefield, or that an earlier check moves, is not
    /// acted on: its candidacy ended.
    fn stage_check(
        &self,
        c: usize,
        set: &[u8],
        moved: &mut [u64; MAX_WORDS],
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        let exile = zone::exile(self.n);
        for si in bits(set, self.hi) {
            let Some(s) = self.slots.get(si).filter(|s| {
                !word_has(moved, si)
                    && s.zone != zone::NONE
                    && !(s.zone == exile && !from_elsewhere(c))
            }) else {
                continue;
            };
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            if c == obj::COUNTERS {
                let k = sba_cand::counters_in(self.spill, s, counter::PLUS_ONE)
                    .min(sba_cand::counters_in(self.spill, s, counter::MINUS_ONE));
                for id in [counter::PLUS_ONE, counter::MINUS_ONE] {
                    rows.push(
                        Event::new(K::RemoveCounters, 0)
                            .with_a(o)
                            .with_c(id as u32 | k.min(0xFFFF) << 8),
                    )?;
                }
            } else if stays(c) {
                // 704.5n, 704.5p: it becomes unattached and stays put.
                rows.push(Event::new(K::Unattach, 0).with_a(o))?;
            } else if let Some((to, cause)) = action_of(c, s.owner() as usize, self.n) {
                rows.push(Event::zone_move(0, o, to, cause))?;
                if let Some(w) = moved.get_mut(si / 64) {
                    *w |= 1 << (si % 64);
                }
            }
        }
        Ok(())
    }
}

impl Board<'_> {
    /// One `DeathtouchSeen` per candidate of [`obj::DEATHTOUCH_SEEN`], by
    /// slot (CR 704.5h, 702.2b), staged before the moves: a destroyed slot
    /// would be stale after its move, and a replaced destroy keeps the
    /// creature with the mark already clear. The rows always land, so they
    /// are bookkeeping (a pass that only consumed marks performed nothing,
    /// 704.3); the count is returned.
    fn stage_seen(&self, set: &[u8], rows: &mut Rows<'_>) -> Result<usize, StepError> {
        let mut n = 0;
        for si in bits(set, self.hi) {
            let Some(s) = self.slots.get(si).filter(|s| s.zone != zone::NONE) else {
                continue;
            };
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            };
            rows.push(Event::new(K::DeathtouchSeen, 0).with_a(o.to_u32()))?;
            n += 1;
        }
        Ok(n)
    }
}

/// Proposes the pass as one event batch through `act` (CR 704.3; D4, D21).
/// Bookkeeping rows alone are no action: a pass whose batch emitted only
/// them performed nothing.
fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let seats = seat_masks(cx.g, f);
    let live = cx.live_mask();
    let losers = losers(&seats) & live;
    let s = cx.g.regions().slots.len();
    let sb = s / 8;
    if protector::has_tail(f, s) {
        cx.pull(ViewId::Chars)?;
    }
    let decided = cx.read(super::commander::decided_at(f, sb), 2) as u16;
    let v = cx.d.view();
    let (n, kept) = stage_rows(
        cx.g,
        (&v, cx.env.derive.prog),
        f,
        &seats,
        (decided, losers, live),
        cx.env.staged,
    )?;
    if n == 0 {
        return finish(cx, false);
    }
    let next = if losers != 0 {
        stage::LEAVE
    } else {
        stage::DONE
    };
    cx.set(f.at as usize + STEP, 1, u64::from(next))?;
    let env = &mut *cx.env;
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    match act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        Ok(Acted::Done { emitted, .. }) if losers != 0 && usize::from(emitted) > kept => {
            depart(cx, f)
        }
        Ok(Acted::Done { emitted, .. }) => finish(cx, usize::from(emitted) > kept),
        Ok(Acted::Suspended { .. }) => Ok(Flow::Continue),
        Err(e) => Err(act_error(e, f)),
    }
}

/// The departure tail (module doc, Leave): the pass's losers whose left flag
/// is now set in the store leave the game as a second batch (CR 800.4a,
/// 104.2a). A loser whose `SeatLeaves` was dropped is still in the game, so
/// nothing of it ceases and the game does not end.
fn depart<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let left = losers(&seat_masks(cx.g, f)) & !cx.live_mask();
    cx.set(f.at as usize + STEP, 1, u64::from(stage::TAIL))?;
    // A batch of the tail or of a split departure that waits on a choice
    // leaves its frame on top: this frame pops (TAIL) when it is top again.
    if super::leave::tail_batch(cx, left)? || cx.top().map(|t| t.at) != Some(f.at) {
        return Ok(Flow::Continue);
    }
    finish(cx, true)
}

fn act_error(e: ActError, f: FrameRef) -> StepError {
    super::act_error(e, StepError::BadFrame(f.at))
}
