//! `gx-core::control::cast`: Cast (CR 601, 605).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Cast` frame (05-cast-frame.toml) runs CR 601.2a to 601.2i as stages
//! in the header's pc. [`begin`] opens the journal's undo mark first, then
//! pushes the frame, so a rollback removes the frame, the spell's move to
//! the stack and every payment together (CR 601.2, 734; D6):
//!
//! | pc | stage | CR |
//! |---|---|---|
//! | 0 | propose: `PushSpell` | 601.2a |
//! | 1 | announce: modes, alternative and additional costs (none read yet) | 601.2b |
//! | 2 | targets: one `Choose`-class decision per target, posed by this frame; each written by `StackWord` | 601.2c |
//! | 4 | check: every target still legal, else rollback | 601.2e |
//! | 5 | total: the locked cost into the cost plan's pips | 601.2f |
//! | 6 | mana window: mana abilities, then pay | 601.2g, 605.3a |
//! | 7 | pay: the pool pays the plan, else rollback | 601.2h |
//! | 8 | become cast: `CastCommitted`, close the mark, priority to the caster | 601.2i, 117.3c |
//!
//! Stage 6 is the mana window (601.2g): when the caster has a mana ability
//! (the compile-time bit, 605.1a) it may activate, a `Choose`-class decision
//! lists those abilities (class `MANA`) and, once the pool pays the locked
//! total, `DONE`; each activation runs in an `Activate` frame above this one
//! (605.3b). Stage 3 (divide) is not built. [`list`] is the priority listing's direct scan,
//! standing in for `cast_cand`; it and the frame call the same tests
//! ([`castable`], `mana::plan`, `target::legal`), so a listed cast reaches
//! stage 8 whenever its targets exist.

use core::mem::offset_of;

use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::{EmitStore, Event};
use gx_state::event::{EventKind as K, close_mark, open_mark, rollback, stack_word};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::{cost, mana, target};

mod announce;
mod candidates;
use announce::{announce_answer, announce_list};
mod resolving;
use candidates::{candidates, first_candidate};
pub use resolving::{begin_resolving, flag};

const H: usize = FrameHeader::SIZE;
const OBJ: usize = offset_of!(CastFrame, obj);
const SEAT: usize = offset_of!(CastFrame, seat);
const CURSOR: usize = offset_of!(CastFrame, cursor);
const N_TGT: usize = offset_of!(CastFrame, n_tgt);
const MARK: usize = offset_of!(CastFrame, mark);
const PLAN: usize = offset_of!(CastFrame, plan);
const PART: usize = offset_of!(CastFrame, part);
/// The frame's `flags` byte.
const FLAGS: usize = offset_of!(CastFrame, flags);
const MODES: usize = offset_of!(CastFrame, modes);
const FROM: usize = offset_of!(CastFrame, from);
/// Modes a mode word can name (`1 << v`, REVIEW-main F34).
const MAX_MODES: u32 = 32;
/// The cost plan's `x` (05-cost-plan.toml: after the 14-byte pip vector).
const X_AT: usize = PLAN + 14;

/// Stage numbers in the frame header's pc.
pub mod stage {
    /// 601.2a.
    pub const PROPOSE: u16 = 0;
    /// 601.2b: modes, then X.
    pub const ANNOUNCE: u16 = 1;
    /// 601.2c.
    pub const TARGETS: u16 = 2;
    /// 601.2d: one share per target.
    pub const DIVIDE: u16 = 3;
    /// 601.2e.
    pub const CHECK: u16 = 4;
    /// 601.2f.
    pub const TOTAL: u16 = 5;
    /// 601.2g: the mana window.
    pub const MANA: u16 = 6;
    /// 601.2h.
    pub const PAY: u16 = 7;
    /// 601.2i.
    pub const COMMIT: u16 = 8;
}

/// A target code's operand: seat `s` is `s`, slot `i` is `i + 16`.
const SLOT_BASE: u32 = 16;

fn spell_of<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Spell<'p>> {
    let (card, face) = {
        let s = g.regions().slots.get(slot as usize).copied()?;
        (s.card, s.face)
    };
    prog.spell(card, face)
}

/// The controller of stack object `o` (the caster, 601.2a).
fn controller<G: EmitStore>(g: &mut G, o: ObjRef) -> u8 {
    g.regions()
        .slots
        .get(usize::from(o.slot))
        .map_or(0, |s| s.controller())
}

fn header_byte<G: EmitStore>(g: &mut G, off: usize) -> u8 {
    g.regions().seat_fields.get(off).copied().unwrap_or(0)
}

fn stack_empty<G: EmitStore>(g: &mut G) -> bool {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
}

/// Whether the current step is a main phase (CR 505.1, 307.5): the turn
/// plan's cursor names the precombat or postcombat main phase.
fn main_phase<G: EmitStore>(g: &mut G) -> bool {
    let c = g.regions().turn_plan.cursor;
    c == super::step::id::MAIN1 || c == super::step::id::MAIN2
}

/// The cost `spell` locks at 601.2f: its mana cost plus its additional
/// cost; increases and reductions from cost statics are not read yet.
pub fn locked_total(spell: &Spell<'_>) -> Pips {
    cost::total(&spell.cost, &[spell.additional], &[0; 8], &[0; 8])
}

/// Whether `seat` may cast the card in `slot` now: in its hand, a spell,
/// timing (CR 117.1a, 307.5), a legal candidate for every target
/// (CR 601.2c) and a payable total (CR 601.2g). The listing and the frame
/// share it (05 "no dead end").
pub fn castable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    let mut memo = Listing::NEW;
    castable_in(cx, seat, slot, &mut memo)
}

/// What one listing computes once (audit W4B-3, W4B-5): the seat's mana
/// potential, and whether the last card's locked total was payable from it,
/// keyed by its card and face (a hand often holds copies of one card).
struct Listing {
    pot: Option<[u32; gx_state::event::mana::CELLS]>,
    paid: Option<(u16, u8, bool)>,
}

impl Listing {
    const NEW: Self = Self {
        pot: None,
        paid: None,
    };
}

/// [`castable`] with the seat's mana potential computed at most once per
/// listing, not once per hand card, and the payability of the same card's
/// locked total reused ([`Listing`]).
fn castable_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    memo: &mut Listing,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (in_hand, card, face) =
        cx.g.regions()
            .slots
            .get(slot as usize)
            .map_or((false, 0, 0), |s| {
                (s.zone == zone::hand(seat as usize), s.card, s.face)
            });
    // 903.8: a commander its owner may cast from the command zone.
    let command = !in_hand && super::commander::from_command(cx.g, seat, slot);
    let Some(spell) = spell_of(cx.g, prog, slot).filter(|_| in_hand || command) else {
        return Ok(false);
    };
    // 307.5, 117.1a: a sorcery needs the active seat, an empty stack and a
    // main phase (audit W4B-2, REVIEW-main F11).
    // 702.8a: flash, read from the printed face (a card in hand or in the
    // command zone), lets it be cast any time an instant could.
    let flash = prog.face(card, face).keywords & gx_view::chars::kw::FLASH != 0;
    if spell.timing == Timing::Sorcery
        && !flash
        && (header_byte(cx.g, offset_of!(SeatHeader, active)) != seat
            || !stack_empty(cx.g)
            || !main_phase(cx.g))
    {
        return Ok(false);
    }
    // 601.2d: each target of a divided spell gets at least one.
    if spell.divide > 0 && spell.targets.len() > usize::from(spell.divide) {
        return Ok(false);
    }
    for t in spell.targets {
        if first_candidate(cx, t, slot, seat)?.is_none() {
            return Ok(false);
        }
    }
    // The locked total depends only on the card and face (cost statics are
    // not read yet), so a copy of the last card has the same answer.
    if !command
        && let Some((c, f, ok)) = memo.paid
        && (c, f) == (card, face)
    {
        return Ok(ok);
    }
    // The pool and the mana abilities it could still activate (601.2g).
    let cells = match memo.pot {
        Some(c) => c,
        None => {
            let c = super::activate::potential(cx, seat);
            memo.pot = Some(c);
            c
        }
    };
    // 903.8: a commander cast from the command zone pays its tax, so its
    // answer is its own and is never shared with a copy in hand.
    if command {
        let tax = super::commander::tax(cx.g, slot);
        return Ok(mana::plan(&cells, &with_generic(locked_total(&spell), tax), 0).is_some());
    }
    let ok = mana::plan(&cells, &locked_total(&spell), 0).is_some();
    memo.paid = Some((card, face, ok));
    Ok(ok)
}

/// `t` with `n` more generic (the commander tax, CR 903.8, 601.2f).
fn with_generic(mut t: Pips, n: u8) -> Pips {
    if let Some(g) = t.get_mut(gx_prog::spell::GENERIC) {
        *g = g.saturating_add(n);
    }
    t
}

/// Appends `seat`'s cast actions, `code(CAST, slot)` in slot order, to a
/// priority decision's list (05: `legal` lists from `cast_cand`; this
/// direct scan stands in until it is built).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    // Ascending slot order straight from the hand's segment and the
    // seat's commanders in the command zone (903.8), so every card is
    // offered however large the hand (audit W4B-12): each round takes the
    // least slot above the last one.
    let mut last: Option<u16> = None;
    let mut memo = Listing::NEW;
    // The next commander, found again only once it is taken.
    let mut command = super::commander::next_in_command(cx.g, seat, None);
    loop {
        let hand = {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::hand(seat as usize))
                .iter()
                .copied()
                .filter(|&s| last.is_none_or(|l| s > l))
                .min()
        };
        let next = match (hand, command) {
            (Some(h), Some(c)) => Some(h.min(c)),
            (h, c) => h.or(c),
        };
        if next.is_some() && next == command {
            command = super::commander::next_in_command(cx.g, seat, next);
        }
        let Some(slot) = next else {
            return;
        };
        last = Some(slot);
        if castable_in(cx, seat, slot, &mut memo).unwrap_or(false)
            && !sink.push(code(class::CAST, u32::from(slot)))
        {
            return;
        }
    }
}

/// Starts casting the card in `slot` for `seat` (CR 601.2): checks the
/// slot, opens the undo mark, then pushes the `Cast` frame at stage 0 with
/// the mark and the zone it is cast from in it. A refused push rolls the
/// mark back, so no error path leaves it open (REVIEW-main F11).
pub fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<(), StepError> {
    let (s, n) = {
        let r = cx.g.regions();
        (r.slots.get(slot as usize).copied(), r.n)
    };
    let Some(s) = s else {
        return Err(StepError::OutOfRange);
    };
    let from = target::code_of(s.zone, n).unwrap_or(crate::exec::zone_code::HAND);
    let h = open_mark::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    let mut body = [0u8; CastFrame::SIZE - H];
    let obj = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    put(&mut body, OBJ - H, &obj.to_u32().to_le_bytes());
    put(&mut body, SEAT - H, &[seat]);
    put(&mut body, MARK - H, &h.0.to_le_bytes());
    put(&mut body, FROM - H, &[from]);
    if let Err(e) = cx.push(FrameKind::Cast, stage::PROPOSE, &body) {
        rollback::<J, L, G>(cx.g, cx.d, cx.log, h, &mut [], &[])?;
        return Err(e);
    }
    Ok(())
}

fn put(body: &mut [u8], at: usize, v: &[u8]) {
    if let Some(b) = body.get_mut(at..at + v.len()) {
        b.copy_from_slice(v);
    }
}

fn obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32)
}

/// Rolls the cast back to its mark (CR 601.2, 734.1): the frame, the spell's
/// move and every payment are undone; the seat keeps priority.
pub fn abandon<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    rollback::<J, L, G>(cx.g, cx.d, cx.log, h, &mut [], &[])?;
    Ok(Flow::Continue)
}

/// The `Cast` frame's handler: runs the stage in its pc.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    let Some(spell) = spell_of(cx.g, prog, o.slot) else {
        return abandon(cx, f);
    };
    match f.pc {
        stage::PROPOSE => {
            let b = cx.batch()?;
            let ev = Event::new(K::PushSpell, b)
                .with_a(o.to_u32())
                .with_b(u32::from(spell.routine))
                .with_seat(seat);
            let new = cx.emit_with(&ev, &[])?;
            cx.set(at + OBJ, 4, u64::from(new.to_u32()))?;
            cx.set(at + N_TGT, 1, spell.targets.len().min(8) as u64)?;
            let next = if spell.modes > 0 || spell.x {
                stage::ANNOUNCE
            } else {
                stage::TARGETS
            };
            cx.set_pc(f.at, next)?;
            Ok(Flow::Continue)
        }
        stage::ANNOUNCE => {
            let part = cx.read(at + PART, 1) as u8;
            if announcing(&spell, part).is_some() {
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::TARGETS).map(|()| Flow::Continue)
        }
        stage::DIVIDE => {
            if (cx.read(at + CURSOR, 1) as usize) < spell.targets.len().min(8) {
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::CHECK).map(|()| Flow::Continue)
        }
        stage::TARGETS => {
            let i = cx.read(at + CURSOR, 1) as usize;
            if i >= spell.targets.len().min(8) {
                // 601.2d follows the targets when the spell divides.
                if spell.divide > 0 {
                    cx.set(at + CURSOR, 1, 0)?;
                    cx.set_pc(f.at, stage::DIVIDE)?;
                } else {
                    cx.set_pc(f.at, stage::CHECK)?;
                }
                return Ok(Flow::Continue);
            }
            Ok(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            }))
        }
        stage::CHECK => {
            if !targets_legal(cx, o, &spell)? {
                return abandon(cx, f);
            }
            cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue)
        }
        stage::TOTAL => {
            // 118.9: cast without paying its mana cost; additional costs stay.
            let free = cx.read(at + FLAGS, 1) as u8 & flag::FREE != 0;
            let mut t = if free {
                cost::total(&[0; 8], &[spell.additional], &[0; 8], &[0; 8])
            } else {
                locked_total(&spell)
            };
            // 903.8: the commander tax, an additional cost that stays
            // when the spell is cast without paying its mana cost (118.9).
            if cx.read(at + FROM, 1) as u8 == crate::exec::zone_code::COMMAND {
                t = with_generic(t, super::commander::tax(cx.g, o.slot));
            }
            // 601.2f: X counts in the total as generic (107.3).
            let x = cx.read(at + X_AT, 2) as u8;
            if let Some(g) = t.get_mut(gx_prog::spell::GENERIC) {
                *g = g.saturating_add(x);
            }
            cx.set(at + PLAN, 8, u64::from_le_bytes(t))?;
            cx.set_pc(f.at, stage::MANA).map(|()| Flow::Continue)
        }
        stage::MANA => {
            // 601.2g: with a mana ability to activate the caster decides
            // (activate one, or pay); with none the pool pays as it is.
            if super::activate::any_mana(cx, seat) {
                return Ok(Flow::Decide(Ask {
                    seat,
                    answerer: seat,
                    kind: DecisionKind::Choose,
                }));
            }
            cx.set_pc(f.at, stage::PAY).map(|()| Flow::Continue)
        }
        stage::PAY => {
            let t = cx.read(at + PLAN, 8).to_le_bytes();
            if !mana::pay(cx, seat, &t, 0)? {
                return abandon(cx, f);
            }
            cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue)
        }
        stage::COMMIT => commit(cx, f, o, seat),
        _ => Err(StepError::BadFrame(f.at)),
    }
}

/// The targets of stack object `o` (the targets pool run `targets_at`
/// names); `count` entries, each `NONE` when unwritten.
pub fn targets_of<G: EmitStore>(g: &mut G, o: ObjRef, count: usize) -> [u32; 8] {
    let mut out = [ObjRef::NONE.to_u32(); 8];
    let r = g.regions();
    let run = r
        .slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.targets_at));
    let Some((first, n)) = run else {
        return out;
    };
    for (i, v) in out.iter_mut().enumerate().take(count.min(n).min(8)) {
        if let Some(t) = r.targets.get(first + i) {
            *v = t.to_u32();
        }
    }
    out
}

fn targets_legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let n = spell.targets.len().min(8);
    let t = targets_of(cx.g, o, n);
    let by = controller(cx.g, o);
    for (spec, v) in spell.targets.iter().zip(t) {
        if !target::legal(cx, spec, v, by)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 601.2i: `CastCommitted` through `act`, so cast triggers and
/// replacements see it (D4, REVIEW-main F8); the mark closes, the frame
/// pops, and the caster receives priority with the pass count reset (CR
/// 117.3c). A `CastCommitted` that waits on a choice sets
/// [`flag::COMMITTED`]; the next entry only closes the mark.
fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::COMMITTED == 0 {
        // `cause` is the zone the spell was cast from (03 `CastCommitted`).
        let from = cx.read(at + FROM, 1) as u8;
        let ev = Event::new(K::CastCommitted, 0)
            .with_a(o.to_u32())
            .with_cause(from);
        if super::step::propose_one(cx, f.at, ev)? == super::step::Proposed::Suspended {
            cx.set(at + FLAGS, 1, u64::from(fl | flag::COMMITTED))?;
            return Ok(Flow::Continue);
        }
    }
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark(cx.g, h).map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    cx.pop()?;
    // 608.2g: cast during a resolution, it returns to the `Resolve` frame
    // with no priority; the routine goes on.
    if cx
        .frame(f.below)
        .is_some_and(|p| p.kind == FrameKind::Resolve)
    {
        return Ok(Flow::Continue);
    }
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
    }
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(seat), &[])?;
    Ok(Flow::Continue)
}

/// The target decision's list: every legal candidate for the target at the
/// frame's cursor, ascending (seats, then slots + 16).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if kind == DecisionKind::Choose && f.pc == stage::MANA {
        window(cx, f, sink);
        return;
    }
    if kind == DecisionKind::Choose && matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        announce_list(cx, f, sink);
        return;
    }
    if kind != DecisionKind::Choose || f.pc != stage::TARGETS {
        return;
    }
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    let Some(spell) = spell_of(cx.g, prog, o.slot) else {
        return;
    };
    if let Some(spec) = spell.targets.get(i) {
        let by = controller(cx.g, o);
        let _ = candidates(cx, spec, o.slot, by, |c| {
            sink.push(code(class::CHOOSE, c));
            true
        });
    }
}

/// Answers a target decision: the chosen target is written by `StackWord`
/// and the cursor moves on (CR 601.2c).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == stage::MANA {
        return answer_window(cx, f, action);
    }
    if matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        return announce_answer(cx, f, action);
    }
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let o = obj(cx, f);
    let i = cx.read(at + CURSOR, 1) as u8;
    let n = cx.read(at + N_TGT, 1) as u8;
    let a = arg_of(action);
    // 601.2c, 115.5: only a listed candidate, never the spell itself
    // (REVIEW-main F12).
    let seats = cx.seats() as u32;
    if (a < SLOT_BASE && a >= seats) || a == SLOT_BASE + u32::from(o.slot) {
        return Err(StepError::OutOfRange);
    }
    let v = if a < SLOT_BASE {
        a
    } else {
        let slot = (a - SLOT_BASE) as usize;
        let inc =
            cx.g.regions()
                .slots
                .get(slot)
                .map(|s| s.incarnation)
                .ok_or(StepError::OutOfRange)?;
        ObjRef {
            slot: slot as u16,
            incarnation: inc,
        }
        .to_u32()
    };
    let prog = cx.env.derive.prog;
    let spec = spell_of(cx.g, prog, o.slot).and_then(|s| s.targets.get(usize::from(i)).copied());
    let Some(spec) = spec else {
        return Err(StepError::OutOfRange);
    };
    let by = controller(cx.g, o);
    if !target::legal(cx, &spec, v, by)? {
        return Err(StepError::OutOfRange);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::TARGETS, i, n));
    cx.emit_with(&ev, &[])?;
    cx.set(at + CURSOR, 1, u64::from(i) + 1)
}

/// The mana window's list (CR 601.2g, 605.3a): the caster's mana
/// abilities, then `DONE` (pay now) when the pool pays the locked total.
fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    super::activate::list_paying(cx, seat, sink);
    let t = cx.read(at + PLAN, 8).to_le_bytes();
    let cells = mana::pool(cx.g, seat);
    if mana::plan(&cells, &t, 0).is_some() {
        sink.push(code(class::DONE, 0));
    }
}

/// Answers the mana window: a mana ability pushes its `Activate` frame
/// above this one (CR 605.3b; the window is posed again when it pops);
/// `DONE` moves on to payment (601.2h).
fn answer_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    match class_of(action) {
        class::MANA => {
            let (slot, i) = super::activate::split(arg_of(action));
            if !super::activate::activatable(cx, seat, slot, i, true) {
                return Err(StepError::OutOfRange);
            }
            super::activate::begin(cx, seat, slot, i)
        }
        class::DONE => cx.set_pc(f.at, stage::PAY),
        _ => Err(StepError::OutOfRange),
    }
}

/// A `Choose`-class decision for the caster, posed by this frame.
fn ask(seat: u8) -> Flow {
    Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    })
}

/// What stage 1 still announces (CR 601.2b: modes, then X), from the
/// frame's `part` byte: 0 nothing yet, 1 the mode chosen, 2 done.
fn announcing(spell: &Spell<'_>, part: u8) -> Option<Announce> {
    if spell.modes > 0 && part == 0 {
        Some(Announce::Mode)
    } else if spell.x && part < 2 {
        Some(Announce::X)
    } else {
        None
    }
}

/// A stage 1 choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Announce {
    /// One of the spell's modes (CR 700.2a).
    Mode,
    /// The value of X (CR 107.3a).
    X,
}

/// The frame's spell and stack object.
fn frame_spell<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &'p dyn gx_view::derive::Program,
    f: FrameRef,
) -> Option<(Spell<'p>, ObjRef)> {
    let o = obj(cx, f);
    spell_of(cx.g, prog, o.slot).map(|s| (s, o))
}

/// The largest X `seat` can pay on top of `spell`'s total (CR 107.3a,
/// 601.2f; 05 "X max"): payability is monotone in the generic count, so a
/// binary search over the units the pool and its mana abilities could make.
fn x_max<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    spell: &Spell<'_>,
) -> u8 {
    let cells = super::activate::potential(cx, seat);
    let base = locked_total(spell);
    let generic = base.get(gx_prog::spell::GENERIC).copied().unwrap_or(0);
    let units: u32 = cells
        .iter()
        .map(|&c| u32::from(gx_state::event::mana::count(c)))
        .sum();
    let pays = |x: u8| {
        let mut t = base;
        if let Some(g) = t.get_mut(gx_prog::spell::GENERIC) {
            *g = generic.saturating_add(x);
        }
        mana::plan(&cells, &t, 0).is_some()
    };
    let (mut lo, mut hi) = (0u8, units.min(u32::from(u8::MAX - generic)) as u8);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if pays(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

/// Share `i` of stack object `o`'s divided amount, 0 when unwritten.
pub fn share_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef, i: usize) -> u16 {
    let r = g.regions();
    let run = r
        .slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.choice_at));
    let (w, hi) = stack_word::share_at(i);
    let word = run
        .filter(|&(_, n)| w < n)
        .and_then(|(first, _)| r.choices.get(first + w).copied())
        .unwrap_or(0);
    if hi { (word >> 16) as u16 } else { word as u16 }
}

/// The mode word of stack object `o` (CR 601.2b): bit m set for each
/// chosen mode m, 0 when it has no choice run (the run's word 0, 05).
pub fn mode_of<G: EmitStore + ?Sized>(g: &mut G, o: ObjRef) -> u32 {
    let r = g.regions();
    r.slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.choice_at))
        .and_then(|(first, _)| r.choices.get(first).copied())
        .unwrap_or(0)
}

/// The choice-pool words of `spell`'s run: the mode word, then two shares
/// a word; none when it neither has modes nor divides.
fn choice_words(spell: &Spell<'_>) -> u8 {
    let n = if spell.divide > 0 {
        spell.targets.len().min(8)
    } else {
        0
    };
    if spell.modes > 0 || spell.divide > 0 {
        stack_word::run_words(n) as u8
    } else {
        0
    }
}

/// The bounds of target `i`'s share (CR 601.2d): at least 1, and at most
/// what is left after one for each target still to come, so the total
/// comes out exact (05 "no dead end"); the last target takes the rest.
fn share_bounds<G: EmitStore>(g: &mut G, o: ObjRef, spell: &Spell<'_>, i: usize) -> (u16, u16) {
    let n = spell.targets.len().min(8);
    let given: u16 = (0..i).map(|k| share_of(g, o, k)).sum();
    let left = spell.divide.saturating_sub(given);
    let max = left.saturating_sub((n - 1 - i.min(n - 1)) as u16);
    if i + 1 == n { (left, left) } else { (1, max) }
}
