//! `gx-core::control::activate::costs`: an activated ability's cost parts
//! past mana and `{T}` (CR 602.2b, 601.2h, 118.3): sacrifice the source,
//! sacrifice chosen permanents, discard chosen cards, pay life.
//!
//! They are paid at stage [`super::stage::COSTS`], after the mana and
//! `{T}` (so those find the source where it was, 601.2h lets the parts be
//! paid in any order), under the activation's undo mark (D6). The frame's `part`
//! byte is the progress: the leg in bits 0 to 3, the objects chosen for it
//! in bits 4 to 7. A leg that needs a choice (which permanent, which card)
//! poses one `Choose` decision of the activator per object, listing every
//! candidate as slot + 16, ascending; each answer is paid at once, through
//! `act`, so replacements and look-back triggers see it (D4).
//!
//! Cost: an ability with no leg never enters this module (`costs` empty is
//! one compare in [`super::ready`]); listing one with legs counts the
//! candidates of each chosen leg once.

use core::mem::offset_of;

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Ability, Leg, leg};
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use crate::act;
use crate::legal::{Sink, arg_of, class, class_of, code};

const PART: usize = offset_of!(CastFrame, part);
const SEAT: usize = offset_of!(CastFrame, seat);
const OBJ: usize = offset_of!(CastFrame, obj);
/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
const SLOT_BASE: u32 = 16;

/// Whether the object in `si` may pay leg `l` for `seat` with source
/// `me`: a permanent it controls (layer 2) for a sacrifice, never the
/// source for "another", a card in its hand for a discard, that passes the
/// leg's filter; never phased out (CR 702.26b).
fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    (seat, me): (u8, u16),
    si: usize,
) -> bool {
    if l.kind == leg::SACRIFICE_OTHER && si == usize::from(me) {
        return false;
    }
    let (z, st, obj, src) = {
        let r = cx.g.regions();
        let at = |i: usize| {
            r.slots.get(i).map_or(0, |s| {
                ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        };
        match r.slots.get(si) {
            Some(s) => (s.zone, s.status, at(si), at(usize::from(me))),
            None => return false,
        }
    };
    let n = cx.g.regions().n;
    let want = if l.kind == leg::DISCARD {
        zone::hand(usize::from(seat))
    } else {
        zone::battlefield(n)
    };
    if z != want || st & status::PHASED_OUT != 0 {
        return false;
    }
    let v = cx.d.view();
    let Some(e) = gx_view::chars::get(&v, si) else {
        return false;
    };
    if l.kind != leg::DISCARD && e.controller() != seat {
        return false;
    }
    let c = gx_view::chars::candidate(cx.env.derive.prog, &e, obj, &l.filter);
    let fx = FilterCx {
        controller: seat,
        source: src,
    };
    pf::test(&l.filter, &c, &fx)
}

/// Calls `f` with each slot that may pay leg `l` for `seat`, ascending,
/// until it returns false.
fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    seat: (u8, u16),
    mut f: impl FnMut(u16) -> bool,
) {
    if cx.pull(ViewId::Chars).is_err() {
        return;
    }
    let s = cx.g.regions().slots.len();
    for si in 0..s {
        if fits(cx, l, seat, si) && !f(si as u16) {
            return;
        }
    }
}

/// Whether `seat` can pay every leg of `ab` from source `slot` now (CR
/// 602.2b): life it has (119.4), the source on the battlefield, and
/// enough candidates for each chosen leg.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    ab.costs.iter().all(|l| match l.kind {
        leg::LIFE => {
            cx.g.regions()
                .seats
                .get(usize::from(seat))
                .is_some_and(|s| s.life >= i32::from(l.n))
        }
        leg::SACRIFICE_SELF => true,
        leg::SACRIFICE | leg::SACRIFICE_OTHER | leg::DISCARD => {
            let mut k = 0u16;
            each(cx, l, (seat, slot), |_| {
                k += 1;
                k < l.n
            });
            k >= l.n
        }
        _ => false,
    })
}

/// What the cost stage did.
pub(super) enum Paid {
    /// Every leg is paid.
    Done,
    /// It paid one part or poses a choice: the frame runs on.
    On(Flow),
    /// A leg cannot be paid: the caller rolls the activation back.
    Fail,
}

/// Runs the cost stage: pays the leg in `part`, or poses its next choice.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let part = cx.read(at + PART, 1) as u8;
    let (i, k) = (part & 15, part >> 4);
    let Some(l) = ab.costs.get(usize::from(i)) else {
        cx.set(at + PART, 1, 0)?;
        return Ok(Paid::Done);
    };
    let next = |i: u8| u64::from(i + 1);
    match l.kind {
        leg::LIFE => {
            let life =
                cx.g.regions()
                    .seats
                    .get(usize::from(seat))
                    .map_or(0, |s| s.life);
            if life < i32::from(l.n) {
                return Ok(Paid::Fail);
            }
            cx.set(at + PART, 1, next(i))?;
            let ev = Event::lose_life(0, seat, u32::from(l.n), src.to_u32());
            emit(cx, f, &ev)?;
        }
        leg::SACRIFICE_SELF => {
            cx.set(at + PART, 1, next(i))?;
            sacrifice(cx, f, src)?;
        }
        _ if u16::from(k) >= l.n => cx.set(at + PART, 1, next(i))?,
        _ => {
            return Ok(Paid::On(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            })));
        }
    }
    Ok(Paid::On(Flow::Continue))
}

/// Proposes one event through `act` (D4).
fn emit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: &Event,
) -> Result<(), StepError> {
    let env = &mut *cx.env;
    act::act::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        &mut env.derive,
        core::slice::from_ref(ev),
        &[],
        &[],
    )
    .map(|_| ())
    .map_err(|e| super::super::replace::step_error(e, f))
}

/// CR 701.21a: the object moves to its owner's graveyard, cause sacrifice.
fn sacrifice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    let owner =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map_or(0, |s| s.owner());
    let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
    emit(
        cx,
        f,
        &Event::zone_move(0, o.to_u32(), to, Cause::Sacrifice),
    )
}

/// The leg the frame's `part` names, if it is a chosen one.
fn chosen_leg<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'a>,
) -> Option<(Leg, u8)> {
    let part = cx.read(f.at as usize + PART, 1) as u8;
    let l = *ab.costs.get(usize::from(part & 15))?;
    matches!(l.kind, leg::SACRIFICE | leg::SACRIFICE_OTHER | leg::DISCARD).then_some((l, part))
}

/// The cost decision's list: each candidate for the leg in `part`, as
/// `CHOOSE | slot + 16`, ascending; never the source for a sacrifice it
/// also pays as "this".
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    sink: &mut Sink,
) {
    let Some((l, _)) = chosen_leg(cx, f, ab) else {
        return;
    };
    let seat = who(cx, f);
    each(cx, &l, seat, |si| {
        sink.push(code(class::CHOOSE, u32::from(si) + SLOT_BASE))
    });
}

/// Answers a cost decision: the chosen object is checked and paid at once
/// (CR 601.2h), and the leg's count moves on.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    action: u32,
) -> Result<(), StepError> {
    let (l, part) = chosen_leg(cx, f, ab).ok_or(StepError::OutOfRange)?;
    let a = arg_of(action);
    if class_of(action) != class::CHOOSE || a < SLOT_BASE {
        return Err(StepError::OutOfRange);
    }
    let si = (a - SLOT_BASE) as usize;
    let seat = who(cx, f);
    cx.pull(ViewId::Chars)?;
    if !fits(cx, &l, seat, si) {
        return Err(StepError::OutOfRange);
    }
    let inc = cx.g.regions().slots.get(si).map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    cx.set(f.at as usize + PART, 1, u64::from(part.wrapping_add(16)))?;
    if l.kind == leg::DISCARD {
        let to = pack_dest(zone::graveyard(usize::from(seat.0)), Pos::Top);
        return emit(cx, f, &Event::zone_move(0, o.to_u32(), to, Cause::Discard));
    }
    sacrifice(cx, f, o)
}

/// The frame's activator and source slot.
fn who<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (u8, u16) {
    let at = f.at as usize;
    let src = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    (cx.read(at + SEAT, 1) as u8, src.slot)
}
