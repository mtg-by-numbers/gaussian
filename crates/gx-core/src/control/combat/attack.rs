//! `gx-core::control::combat::attack`: the `DeclareAttackers` frame (CR 508.1).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Flow"; D16.
//!
//! The frame poses one decision per action: `ATTACK(slot, target)` for every
//! candidate at or after the frame's cursor and every legal target, then
//! `DONE`. A candidate is an untapped, phased-in, non-summoning-sick creature
//! the attacking seat controls (CR 508.1a, 302.6); a target is a live
//! opponent or a planeswalker an opponent controls (CR 508.1b, 506.2; at four
//! seats every opponent defends). Choosing one proposes one `DeclareAttacker`
//! through `act` (so "whenever ... attacks" observes it, 508.1m) and moves the
//! cursor past that slot; `DONE` taps every declared attacker in one batch
//! (508.1f) and pops.
//!
//! **Requirements and restrictions** (508.1c, 508.1d): a restriction is a
//! `chars` rule bit ([`super::rule`]); a requirement is one too, with goad's
//! per-goader targets read by [`super::require`], which makes the list hold
//! only the options that reach the requirement maximum and withholds `DONE`
//! while a creature able to obey its requirement has not attacked. The
//! general solver hook is [`super::solver::attack_extendable`]. Attack costs
//! (508.1g to 508.1j) are not built, so the 508.1a undo mark is not opened.

use core::mem::offset_of;

use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d10_combat::FrameAttackers;
use gx_state::zone::status;

use super::{SlotSet, TARGET_OBJ, Unit, kw, operand, split, ty};
use crate::control::step::{propose, propose_one, stage};
use crate::control::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError,
};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The frame's stages (its header `pc`).
pub mod pc {
    /// Offer one more attacker, or finish.
    pub const DECLARE: u16 = 0;
    /// Tap the attackers (CR 508.1f).
    pub const TAP: u16 = 1;
    /// Pop.
    pub const POP: u16 = 2;
}

const H: usize = FrameHeader::SIZE;
const SEAT: usize = offset_of!(FrameAttackers, seat);
const CURSOR: usize = offset_of!(FrameAttackers, cursor);
const DECLARED: usize = offset_of!(FrameAttackers, declared);

/// Pushes the frame for attacking seat `seat` (CR 508.1).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u16, StepError> {
    let mut body = [0u8; FrameAttackers::SIZE - H];
    if let Some(b) = body.get_mut(SEAT - H) {
        *b = seat;
    }
    cx.push(FrameKind::DeclareAttackers, pc::DECLARE, &body)
}

/// The frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    match f.pc {
        pc::DECLARE => {
            let seat = cx.read(f.at as usize + SEAT, 1) as u8;
            let mut s = Sink::nth(0);
            options(cx, f, &mut s);
            if s.found().is_some_and(|c| class_of(c) == class::ATTACK) {
                return Ok(Flow::Decide(Ask {
                    seat,
                    answerer: seat,
                    kind: DecisionKind::DeclareAttackers,
                }));
            }
            cx.set_pc(f.at, pc::TAP)?;
        }
        pc::TAP => {
            cx.set_pc(f.at, pc::POP)?;
            tap(cx, f.at)?;
        }
        _ => cx.pop()?,
    }
    Ok(Flow::Continue)
}

/// The legal list: `ATTACK` codes in slot then target order, then `DONE`.
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) {
    if options(cx, f, sink) {
        sink.push(code(class::DONE, 0));
    }
}

/// Pushes every `ATTACK` code; `false` once the sink stopped.
fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> bool {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    super::pull(cx);
    // One pass over the battlefield for the candidates and one for the
    // planeswalkers they may attack, not a slot scan per candidate (F39).
    let field = super::field(cx);
    let walkers = walkers(cx, seat, &field);
    // CR 508.1d: the first candidate with a requirement stands in the way of
    // every later slot and of `DONE` until it attacks.
    let owed = required(cx, &field, from, seat);
    for slot in super::members(&field, from) {
        if owed.is_some_and(|o| slot > o) {
            break;
        }
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        if !candidate(cx, &u, seat) {
            continue;
        }
        if !targets(cx, seat, &u, &walkers, sink) {
            return false;
        }
    }
    owed.is_none()
}

/// The first slot at or after `from` holding a candidate that attacks each
/// combat if able (CR 508.1d), when a live opponent exists to attack.
fn required<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    field: &SlotSet,
    from: usize,
    seat: u8,
) -> Option<usize> {
    if !cx.env.derive.prog.has_rules() || cx.live_mask() & !(1 << seat) == 0 {
        return None;
    }
    super::members(field, from).find(|&slot| {
        super::unit(cx, slot)
            .is_some_and(|u| candidate(cx, &u, seat) && super::require::must_attack(cx, &u))
    })
}

/// The planeswalkers and battles on `field` a live opponent of `seat` controls
/// (CR 508.1b).
#[inline(never)]
fn walkers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    field: &SlotSet,
) -> SlotSet {
    let live = cx.live_mask();
    let mut set = [0u32; super::super::activate::SLOT_WORDS];
    for p in super::members(field, 0) {
        let enemy = super::unit(cx, p).is_some_and(|w| {
            w.types & (ty::PLANESWALKER | ty::BATTLE) != 0
                && w.controller != seat
                && live & (1 << w.controller) != 0
        });
        if enemy && let Some(w) = set.get_mut(p / 32) {
            *w |= 1 << (p % 32);
        }
    }
    set
}

/// CR 508.1a: an untapped creature `seat` controls that is not attacking,
/// has no defender (702.3b) and is not summoning sick unless it has haste
/// (302.6, 702.10b).
fn candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> bool {
    // CR 508.1, 613.11: a rule that keeps it from attacking (the rule family's).
    if !super::rule::may_attack(cx, u, seat) || !super::attack_ext::extra(cx, u, seat) {
        return false;
    }
    let sick = u.status & status::SICK != 0 && !u.any(kw::HASTE);
    u.controller == seat
        && u.types & ty::CREATURE != 0
        && !sick
        && !u.any(kw::DEFENDER)
        && u.status & (status::TAPPED | status::ATTACKING | status::BLOCKING) == 0
}

/// Pushes `slot`'s `ATTACK` codes: each live opponent, then each planeswalker
/// an opponent controls, in slot order (CR 508.1b).
fn targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    u: &Unit,
    walkers: &SlotSet,
    sink: &mut Sink,
) -> bool {
    let slot = u.obj.slot;
    let live = cx.live_mask();
    let n = cx.seats();
    // CR 508.1d, 701.15b: a required attacker goes where it obeys the most.
    let pref = super::require::must_attack(cx, u).then(|| super::require::pref(cx, u, seat));
    let ok = |t: u32| pref.as_ref().is_none_or(|p| p.allows(t));
    for s in 0..n as u8 {
        if s != seat
            && live & (1 << s) != 0
            && ok(s as u32)
            && super::solver::attack_extendable(slot, s as u32)
            && !sink.push(code(class::ATTACK, operand(slot, s as u32)))
        {
            return false;
        }
    }
    for p in super::members(walkers, 0) {
        let t = TARGET_OBJ + p as u32;
        // The planeswalker targets ask the solver too (CR 508.1c; F30).
        if ok(t)
            && super::solver::attack_extendable(slot, t)
            && !sink.push(code(class::ATTACK, operand(slot, t)))
        {
            return false;
        }
    }
    true
}

/// Whether `ATTACK(arg)` is in the frame's current list: the same tests
/// [`options`] runs, for one slot and one target.
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    arg: u32,
) -> bool {
    let (slot, t) = split(arg);
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    super::pull(cx);
    let live = cx.live_mask();
    let Some(u) = super::unit(cx, slot as usize).filter(|u| candidate(cx, u, seat)) else {
        return false;
    };
    if (slot as usize) < from {
        return false;
    }
    // CR 508.1d, 701.15b: not past a required attacker, and the targets that
    // obey the most of its goads only.
    let field = super::field(cx);
    if required(cx, &field, from, seat).is_some_and(|o| slot as usize > o) {
        return false;
    }
    if super::require::must_attack(cx, &u) && !super::require::pref(cx, &u, seat).allows(t) {
        return false;
    }
    if t < TARGET_OBJ {
        return t as usize != seat as usize
            && (t as usize) < cx.seats()
            && live & (1 << t) != 0
            && super::solver::attack_extendable(slot, t);
    }
    super::solver::attack_extendable(slot, t)
        && super::unit(cx, (t - TARGET_OBJ) as usize).is_some_and(|w| {
            w.types & (ty::PLANESWALKER | ty::BATTLE) != 0
                && w.controller != seat
                && live & (1 << w.controller) != 0
        })
}

/// The answer: `ATTACK` proposes one `DeclareAttacker` (the cursor moves on
/// first, so a suspended batch never repeats); `DONE` moves to tapping.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    match class_of(action) {
        class::DONE if owes(cx, f) => Err(StepError::OutOfRange),
        class::DONE => cx.set_pc(f.at, pc::TAP),
        class::ATTACK if offered(cx, f, arg_of(action)) => declare(cx, f, arg_of(action)),
        _ => Err(StepError::OutOfRange),
    }
}

/// Whether a required attacker has not attacked yet (CR 508.1d): the
/// declaration cannot end.
fn owes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    super::pull(cx);
    let field = super::field(cx);
    required(cx, &field, from, seat).is_some()
}

fn declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    arg: u32,
) -> Result<(), StepError> {
    let (slot, t) = split(arg);
    let at = f.at as usize;
    cx.set(at + CURSOR, 2, slot as u64 + 1)?;
    let k = cx.read(at + DECLARED, 2);
    cx.set(at + DECLARED, 2, k.saturating_add(1))?;
    let obj = live_ref(cx, slot).ok_or(StepError::OutOfRange)?;
    let seat = cx.read(at + SEAT, 1) as u8;
    // The seats are layer 2's (D12, CR 508.1a, 508.1b): the attacking
    // player, and a planeswalker's or battle's controller in `chars`.
    let (target, def) = if t < TARGET_OBJ {
        (t, t as u8)
    } else {
        let p = (t - TARGET_OBJ) as u16;
        let def = super::unit(cx, usize::from(p))
            .ok_or(StepError::OutOfRange)?
            .controller;
        let r = live_ref(cx, p).ok_or(StepError::OutOfRange)?;
        (r.to_u32(), def)
    };
    let ev = Event::new(K::DeclareAttacker, 0)
        .with_a(obj.to_u32())
        .with_b(target)
        .with_seat(seat)
        .with_c(u32::from(def) + 1);
    propose_one(cx, f.at, ev)?;
    Ok(())
}

fn live_ref<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<ObjRef> {
    let r = cx.g.regions();
    let s = r.slots.get(slot as usize)?;
    (s.incarnation != 0).then_some(ObjRef {
        slot,
        incarnation: s.incarnation,
    })
}

/// CR 508.1f: every declared attacker taps, in one batch through `act`,
/// except one with vigilance (702.20b).
fn tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    let mut k = 0;
    // One pull for the whole batch: nothing is emitted until `propose` (F39).
    super::pull(cx);
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        let declared = c.flags & combat_flag::ENTERED == 0;
        if !declared || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let slot = ObjRef::from_u32(c.obj).slot as usize;
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        if u.status & status::TAPPED == 0 && !u.any(kw::VIGILANCE) {
            stage(cx, k, Event::tap(0, c.obj))?;
            k += 1;
        }
    }
    propose(cx, at, k)?;
    Ok(())
}
