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

mod resolving;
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

fn header_byte<G: EmitStore>(g: &mut G, off: usize) -> u8 {
    g.regions().seat_fields.get(off).copied().unwrap_or(0)
}

fn stack_empty<G: EmitStore>(g: &mut G) -> bool {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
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
    let prog = cx.env.derive.prog;
    let in_hand =
        cx.g.regions()
            .slots
            .get(slot as usize)
            .is_some_and(|s| s.zone == zone::hand(seat as usize));
    let Some(spell) = spell_of(cx.g, prog, slot).filter(|_| in_hand) else {
        return Ok(false);
    };
    if spell.timing == Timing::Sorcery
        && (header_byte(cx.g, offset_of!(SeatHeader, active)) != seat || !stack_empty(cx.g))
    {
        return Ok(false);
    }
    // 601.2d: each target of a divided spell gets at least one.
    if spell.divide > 0 && spell.targets.len() > usize::from(spell.divide) {
        return Ok(false);
    }
    for t in spell.targets {
        if first_candidate(cx, t, slot)?.is_none() {
            return Ok(false);
        }
    }
    // The pool and the mana abilities it could still activate (601.2g).
    let cells = super::activate::potential(cx, seat);
    Ok(mana::plan(&cells, &locked_total(&spell), 0).is_some())
}

/// Candidate target codes for `spec` in ascending order (seats, then slots),
/// never the spell itself (CR 115.5).
fn candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let n = cx.seats();
    for s in 0..n as u32 {
        if target::legal(cx, spec, s)? && !each(s) {
            return Ok(());
        }
    }
    let slots = cx.g.regions().slots.len();
    for i in 0..slots {
        let Some(s) = cx.g.regions().slots.get(i).copied() else {
            break;
        };
        let r = ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        };
        if i as u16 != me && target::legal(cx, spec, r.to_u32())? && !each(SLOT_BASE + i as u32) {
            return Ok(());
        }
    }
    Ok(())
}

fn first_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    me: u16,
) -> Result<Option<u32>, StepError> {
    let mut found = None;
    candidates(cx, spec, me, |c| {
        found = Some(c);
        false
    })?;
    Ok(found)
}

/// Appends `seat`'s cast actions, `code(CAST, slot)` in slot order, to a
/// priority decision's list (05: `legal` lists from `cast_cand`; this
/// direct scan stands in until it is built).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    let hand = {
        let r = cx.g.regions();
        let mut ids = [0u16; 64];
        let seg = zone::segment(r.order, r.zones, r.index, zone::hand(seat as usize));
        let mut k = 0;
        for (d, s) in ids.iter_mut().zip(seg) {
            *d = *s;
            k += 1;
        }
        let ids = ids;
        (ids, k)
    };
    let mut slots = hand.0;
    let k = hand.1.min(slots.len());
    if let Some(s) = slots.get_mut(..k) {
        s.sort_unstable();
    }
    for &slot in slots.iter().take(k) {
        if castable(cx, seat, slot).unwrap_or(false) {
            sink.push(code(class::CAST, u32::from(slot)));
        }
    }
}

/// Starts casting the card in `slot` for `seat` (CR 601.2): opens the undo
/// mark, then pushes the `Cast` frame at stage 0 with the mark in it.
pub fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<(), StepError> {
    let h = open_mark::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    let s = cx.g.regions().slots.get(slot as usize).copied();
    let Some(s) = s else {
        return Err(StepError::OutOfRange);
    };
    let mut body = [0u8; CastFrame::SIZE - H];
    let obj = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    put(&mut body, OBJ - H, &obj.to_u32().to_le_bytes());
    put(&mut body, SEAT - H, &[seat]);
    put(&mut body, MARK - H, &h.0.to_le_bytes());
    cx.push(FrameKind::Cast, stage::PROPOSE, &body)?;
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
    for (spec, v) in spell.targets.iter().zip(t) {
        if !target::legal(cx, spec, v)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 601.2i: `CastCommitted`, the mark closes, the frame pops, and the caster
/// receives priority with the pass count reset (CR 117.3c).
fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let b = cx.batch()?;
    // `cause` is the zone the spell was cast from (03 `CastCommitted`).
    let from = crate::exec::zone_code::HAND;
    cx.emit_with(
        &Event::new(K::CastCommitted, b)
            .with_a(o.to_u32())
            .with_cause(from),
        &[],
    )?;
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
        let _ = candidates(cx, spec, o.slot, |c| {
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

/// Stage 1 and stage 3's lists: a mode index, a value of X (0 to
/// [`x_max`]), or a share, as `CHOOSE` codes in ascending order.
fn announce_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let prog = cx.env.derive.prog;
    let Some((spell, o)) = frame_spell(cx, prog, f) else {
        return;
    };
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let (lo, hi) = if f.pc == stage::DIVIDE {
        let i = cx.read(at + CURSOR, 1) as usize;
        let (lo, hi) = share_bounds(cx.g, o, &spell, i);
        (u32::from(lo), u32::from(hi))
    } else {
        match announcing(&spell, cx.read(at + PART, 1) as u8) {
            Some(Announce::Mode) => (0, u32::from(spell.modes) - 1),
            Some(Announce::X) => (0, u32::from(x_max(cx, seat, &spell))),
            None => return,
        }
    };
    for v in lo..=hi.min(lo + crate::legal::LIST as u32) {
        if !sink.push(code(class::CHOOSE, v)) {
            return;
        }
    }
}

/// Answers stage 1 or stage 3 (CR 601.2b, 601.2d): the mode word, X or a
/// share is written by `StackWord` under the cast's undo mark.
fn announce_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (spell, o) = frame_spell(cx, prog, f).ok_or(StepError::OutOfRange)?;
    let at = f.at as usize;
    let v = arg_of(action);
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let words = choice_words(&spell);
    let (pool, index, count, b) = if f.pc == stage::DIVIDE {
        let i = cx.read(at + CURSOR, 1) as usize;
        let (lo, hi) = share_bounds(cx.g, o, &spell, i);
        if v < u32::from(lo) || v > u32::from(hi) {
            return Err(StepError::OutOfRange);
        }
        // Two shares a word: keep the other half (target i ^ 1).
        let (w, high) = stack_word::share_at(i);
        let other = u32::from(share_of(cx.g, o, i ^ 1));
        let word = if high {
            other | v << 16
        } else {
            v | other << 16
        };
        cx.set(at + CURSOR, 1, (i + 1) as u64)?;
        (stack_word::CHOICES, w as u8, words, word)
    } else {
        match announcing(&spell, cx.read(at + PART, 1) as u8) {
            Some(Announce::Mode) if v < u32::from(spell.modes) => {
                cx.set(at + MODES, 4, 1u64 << v)?;
                cx.set(at + PART, 1, 1)?;
                (stack_word::CHOICES, 0, words, 1 << v)
            }
            Some(Announce::X) => {
                let seat = cx.read(at + SEAT, 1) as u8;
                if v > u32::from(x_max(cx, seat, &spell)) {
                    return Err(StepError::OutOfRange);
                }
                cx.set(at + X_AT, 2, u64::from(v))?;
                cx.set(at + PART, 1, 2)?;
                (stack_word::X, 0, 1, v)
            }
            _ => return Err(StepError::OutOfRange),
        }
    };
    let bt = cx.batch()?;
    let ev = Event::new(K::StackWord, bt)
        .with_a(o.to_u32())
        .with_b(b)
        .with_c(stack_word::c(pool, index, count));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
