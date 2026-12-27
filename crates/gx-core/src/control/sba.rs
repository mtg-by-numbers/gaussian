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
//!    move per slot: cease and non-destroy moves (704.5d, 704.5e, 704.5f,
//!    704.5i, 704.5j, 704.5m, 704.5v, 704.5w, 704.5x, 704.5y, 704.5z, 704.6d) before
//!    destroy moves (704.5g, 704.5h), each in check then slot order, then one
//!    `SeatLeaves` for the losing seats (704.5a to 704.5c, 704.6c). One
//!    `DeathtouchSeen` per candidate of 704.5h's mark goes before the moves.
//! 4. **Leave**: on the frame's next entry, the seats whose left flag the
//!    batch set (never the staged list: a replacement may drop a
//!    `SeatLeaves`) get the rest of their departure (800.4a), or, when one
//!    seat remains, `GameOver` alone (#468), as a second batch
//!    (`leave::tail_batch`).
//!    The stage moves to `TAIL` only once the tail's first batch is in, so a stall stages it again (#429).
//! 5. **Done**: the frame pops. After a pass that performed anything the
//!    `Priority` frame runs CR 117.5's loop again, which gathers again, until
//!    a pass performs nothing (704.3); then [`QUIET`] lets the trigger hook run.
//!
//! The pending actions are bits in the store, so a fork or blob at the
//! legend choice, or at a replacement choice inside `act` (a `Replace` frame
//! above this one), resumes the same pass (D2).

use core::mem::offset_of;

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d09_sba::SbaFrame;
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::{self, OBJ_BUILT, OBJ_CHECKS, SEAT_CHECKS, SeatCheck, obj};

mod bestow;
mod board;
pub(crate) mod prepared;
pub use prepared::copy_slot as prepared_copy_slot;
mod protector;
mod resumed;
mod rows;
mod saga;
mod siege;

use self::board::stage_rows;
pub use self::resumed::resumed;
pub use self::rows::{bits, forget_left};
use self::rows::{has, losers, put_bit};
use super::size::frame_size;
use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::act::{self, ActError, Acted};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};

const H: usize = FrameHeader::SIZE;
const STEP: usize = offset_of!(SbaFrame, step);
const CHOICE: usize = offset_of!(SbaFrame, choice);
const SEAT: usize = offset_of!(SbaFrame, seat);
/// The head's `count` u16 holds the bookkeeping rows (`kept`) of the batch
/// that went to `act`, written by `propose` before the call (09 "Pass"); a
/// frame never reads it for pending actions.
const COUNT: usize = offset_of!(SbaFrame, count);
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
    /// The batch waited on a replacement choice and then emitted only
    /// bookkeeping rows or none: the pass performed nothing (CR 704.3); the
    /// frame pops quiet.
    pub const DROPPED: u8 = 4;
    /// The batch held `SeatLeaves`: the next entry stages the departure
    /// tail of the seats that left (800.4a).
    pub const LEAVE: u8 = 5;
    /// The departure tail's first batch went to `act` or waits on a choice; the frame pops.
    pub const TAIL: u8 = 6;
}

/// Summary bit of the dungeon completion check (CR 704.5t).
const DUNGEON_MASK: u32 = 1 << obj::DUNGEON_DONE;

/// Seat checks whose seats lose the game (CR 704.5a, 704.5b, 704.5c, 704.6c).
const LOSSES: [SeatCheck; 4] = [
    SeatCheck::Life,
    SeatCheck::DrewEmpty,
    SeatCheck::Poison,
    SeatCheck::CommanderDamage,
];

/// Applies the can't-lose mask to the gathered loss candidates (CR 104.3a):
/// a blocked check's seats leave the summary and the frame's seat masks. A
/// blocked draw-from-empty keeps its candidate because 704.5b's flag clear
/// must still run. Returns whether an unblocked candidate remains.
fn mask_losses(
    blocked: u8,
    body: &mut [u8; MAX_BODY],
    summary: &mut u32,
    loss: &mut [u8; SEAT_CHECKS],
    sb: usize,
) -> bool {
    let mut any = false;
    for chk in LOSSES {
        let Some(&m) = loss.get(chk as usize) else {
            continue;
        };
        let masked = if chk == SeatCheck::DrewEmpty {
            m
        } else {
            m & !blocked
        };
        if let Some(b) = loss.get_mut(chk as usize) {
            *b = masked;
        }
        if m != 0 && masked == 0 {
            *summary &= !chk.summary_bit();
        }
        if let Some(b) = body.get_mut(SETS - H + OBJ_CHECKS * sb + chk as usize) {
            *b = masked;
        }
        any |= masked != 0;
    }
    any
}

/// CR 704.5a, 117.5: a seat at 0 or less life loses at this check, with or
/// without an object on the stack. Engine point: wrong, it waits for the
/// stack to empty (debug builds only).
#[inline(always)]
fn zero_life_point<G: EmitStore>(g: &mut G, loss: &mut [u8; SEAT_CHECKS], summary: &mut u32) {
    if gx_state::mutant::LIVE
        && gx_state::mutant::on("zero-life-waits-for-empty-stack")
        && super::priority::stack_top(g).is_some()
        && let Some(b) = loss.get_mut(SeatCheck::Life as usize)
        && *b != 0
    {
        *b = 0;
        *summary &= !SeatCheck::Life.summary_bit();
    }
}

/// Gathers (09 "Pass", gather): pulls `sba_cand` and, when any SBA check has
/// a candidate among the live seats and slots, pushes an `Sba` frame holding
/// every candidate. Returns whether it pushed.
pub fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    // CR 613.1b: the store controller follows layer 2 before the check. An
    // 800.4c exile that waits on a replacement choice runs first.
    if super::follow::sync(cx)? {
        return Ok(true);
    }
    let live = cx.live_mask();
    let s = cx.g.regions().slots.len();
    let sb = s / 8;
    let len = frame_size(FrameKind::Sba, s, 0) - H;
    let mut any = false;
    // The body is zeroed only once a candidate exists: most passes have
    // none, and the buffer is sized for the largest layout.
    let (mut body, mut summary, mut loss) = {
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
            // A set is empty while its summary bit is clear (the sparse fork
            // relies on it too), so the zeroed body already holds it: no
            // copy and no scan (704.5k's world set is one such).
            let skip = summary & (1 << c) == 0;
            if let (Some(dst), true) = (
                body.get_mut(at..at + sb),
                OBJ_BUILT & (1 << c) != 0 && !skip,
            ) {
                let src = cand.slots(c);
                dst.copy_from_slice(src.get(..sb).ok_or(StepError::Derive)?);
                if (protector::MASK | siege::MASK | saga::MASK | DUNGEON_MASK) & (1 << c) == 0 {
                    any |= src.iter().any(|&b| b != 0);
                }
            }
        }
        let mut loss = [0u8; SEAT_CHECKS];
        for chk in LOSSES {
            if let Some(b) = loss.get_mut(chk as usize) {
                *b = cand.seats(chk) & live;
            }
        }
        (body, summary, loss)
    };
    zero_life_point(cx.g, &mut loss, &mut summary);
    // CR 104.3a: a "can't lose" entry removes its seats from the loss
    // candidates, so a pass whose losses are all blocked ends here: no body
    // write, no frame. A pass with no loss candidate pulls nothing.
    let mut blocked = 0u8;
    if loss.iter().any(|&m| m != 0) {
        let env = &mut *cx.env;
        let idx =
            gx_view::repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
                .map_err(super::derive_error)?;
        blocked = idx.cant_lose();
    }
    any |= mask_losses(blocked, &mut body, &mut summary, &mut loss, sb);
    if summary == 0 {
        return Ok(false);
    }
    if summary & siege::MASK != 0 {
        any |= siege::filter_triggered(cx.g, &mut body, sb, obj::SIEGE_DEFENSE);
    }
    // CR 309.6, 704.5t: a dungeon with a room ability pending or stacked stays.
    // Engine point: it goes before the ability resolves.
    if summary & DUNGEON_MASK != 0 {
        any |= gx_state::mutant::on("dungeon-removed-before-ability")
            || siege::filter_triggered(cx.g, &mut body, sb, obj::DUNGEON_DONE);
    }
    if summary & saga::MASK != 0 {
        cx.pull(ViewId::Chars)?;
        let prog = cx.env.derive.prog;
        any |= saga::filter_chapters(cx.g, prog, &cx.d.view(), &mut body, sb);
    }
    let n_prot = if summary & protector::MASK != 0 {
        protector::filter_attacked(cx.g, &mut body, sb);
        let hi = usize::from(cx.g.regions().header.slot_high);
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

/// The seat asked whether its commander returns: the owner, `seat` (CR
/// 704.6d). Engine point `commander-return-asks-active` (wrong): the active
/// seat is asked instead.
#[inline(always)]
fn return_asker<G: GameStore>(g: &mut G, seat: u8) -> u8 {
    if gx_state::mutant::on("commander-return-asks-active") {
        super::step::active(g)
    } else {
        seat
    }
}

/// The `Sba` frame's handler (09 "Pass": choose, propose, done).
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    match cx.read(at + STEP, 1) as u8 {
        stage::CHOOSE if regather(cx, f)? => Ok(Flow::Continue),
        stage::CHOOSE => match open_legend(cx, f)? {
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
                        let seat = return_asker(cx.g, seat);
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

/// Pops the frame. A pass that performed nothing marks the `Priority` frame
/// below [`QUIET`] (CR 704.3: no more SBA passes until something changes);
/// one that performed an action tells a cleanup `Step` frame below (514.3a).
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    performed: bool,
) -> Result<Flow, StepError> {
    cx.pop()?;
    match cx.top() {
        // Engine point (CR 704.3): wrong, a pass that performed an action is
        // not followed by another check before the trigger hook runs.
        Some(p)
            if (!performed || gx_state::mutant::on("sba-pass-not-repeated"))
                && p.kind == FrameKind::Priority =>
        {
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

/// Whether a legend with key `y` is of the group of `k` (CR 704.5j, 201.2a).
fn in_group(y: Option<LegendKey>, k: LegendKey) -> bool {
    y.is_some_and(|y| sba_cand::same_legend(y, k))
}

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
    // No slot at or past `slot_high` has held an object, so no walk goes there.
    let hi = usize::from(cx.g.regions().header.slot_high);
    let n = cx.seats();
    let facts = cx.g.facts();
    let v = cx.d.view();
    let key = |si: usize| sba_cand::legend_key(&facts, &v, si);
    // A group is decided when a member is no longer pending (the kept one):
    // collect those keys once, so the walk is O(S), not S squared (W4B-7
    // item 7).
    let s = hi.min(facts.slots.len());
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
            (0..s).any(|y| !has(set, y) && in_group(key(y), k))
        } else {
            kept.iter().take(nk).any(|&x| sba_cand::same_legend(x, k))
        }
    };
    for seat in super::priority::apnap(facts.active, live, n) {
        for si in bits(set, s) {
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
/// together), so this runs once per departure. A departure
/// can also take a member out of a group (it ceased or was exiled): a
/// pending legend left with no other of its name and controller leaves the
/// set, so no one-option choice is posed (F3). Returns whether a batch the
/// follow proposed waits in a `Replace` frame now on top (CR 800.4c).
fn regather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let (sb, hi, mut set) = {
        let r = cx.g.regions();
        let sb = r.slots.len() / 8;
        let src = obj_set(r.frames, f, sb, obj::LEGEND);
        if src.iter().all(|&b| b == 0) {
            return Ok(false);
        }
        let mut set = [0u8; MAX_SET];
        if let Some(dst) = set.get_mut(..src.len()) {
            dst.copy_from_slice(src);
        }
        (sb, usize::from(r.header.slot_high), set)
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
            let group = (0..hi).filter(|&y| in_group(key(y), k));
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
        Ok(false)
    }
}

/// The legend choice's legal list: `CHOOSE | OBJECT_BASE + slot` per member
/// of the open group, by slot (canonical order). A view-pool capacity stall
/// is returned, so `step` and `apply` count it (D5).
#[inline(never)]
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind != DecisionKind::Choose {
        return Ok(());
    }
    match choice(cx, f) {
        obj::COMMANDER_RETURN => {
            super::commander::enumerate(cx, f, sink);
            return Ok(());
        }
        obj::PROTECTOR_NONE | obj::PROTECTOR_ILLEGAL => {
            return protector::enumerate(cx, f, sink);
        }
        _ => {}
    }
    let Some((_, k)) = open_legend(cx, f)? else {
        return Ok(());
    };
    let hi = usize::from(cx.g.regions().header.slot_high);
    let facts = cx.g.facts();
    let v = cx.d.view();
    for si in 0..hi.min(facts.slots.len()) {
        if in_group(sba_cand::legend_key(&facts, &v, si), k)
            && !sink.push(code(class::CHOOSE, OBJECT_BASE + si as u32))
        {
            return Ok(());
        }
    }
    Ok(())
}

/// Answers the legend choice: the kept slot must be a member of the open
/// group; its bit is cleared, so the rest of its group goes in the batch.
#[inline(never)]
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
    let x = arg_of(action)
        .checked_sub(OBJECT_BASE)
        .ok_or(StepError::OutOfRange)? as usize;
    let (_, k) = open_legend(cx, f)?.ok_or(StepError::OutOfRange)?;
    let member = {
        let facts = cx.g.facts();
        let v = cx.d.view();
        in_group(sba_cand::legend_key(&facts, &v, x), k)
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
    let has_start = obj_set(cx.g.regions().frames, f, sb, obj::START_ENGINES)
        .iter()
        .any(|&b| b != 0);
    if protector::has_tail(f, s) || has_start {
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
    cx.set(f.at as usize + COUNT, 2, kept as u64)?;
    let next = if losers != 0 {
        stage::LEAVE
    } else {
        stage::DONE
    };
    cx.set(f.at as usize + STEP, 1, u64::from(next))?;
    let env = &mut *cx.env;
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    match act::shuffle::act_via::<J, L, G, C>(
        cx.g,
        cx.d,
        cx.log,
        &mut env.derive,
        (rows, &mut *env.chance),
    ) {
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
    // A batch of the tail or of a split departure that waits on a choice
    // leaves its frame on top: this frame pops (TAIL) when it is top again.
    if super::leave::tail_batch(cx, left, (f.at as usize + STEP, stage::TAIL))?
        || cx.top().map(|t| t.at) != Some(f.at)
    {
        return Ok(Flow::Continue);
    }
    finish(cx, true)
}

fn act_error(e: ActError, f: FrameRef) -> StepError {
    super::act_error(e, StepError::BadFrame(f.at))
}
