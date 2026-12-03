//! `gx-core::control::activate::targets`: the targets of an activated
//! ability (CR 602.2b, 601.2c) and its timing (602.5d, 702.6a: "activate
//! only as a sorcery").
//!
//! An ability with targets goes through stage [`super::stage::TARGETS`]
//! after its `PushAbility`: the stack object is kept in the frame's
//! `modes` word (an ability announces no mode), `cursor` is the target
//! being chosen and `n_tgt` their count. Each choice is a `Choose`
//! decision of the activator listing every legal candidate, written to the
//! stack object by `StackWord` as a spell's are (601.2c), so `Resolve`
//! rechecks them alike (608.2b).
//!
//! Cost: a target-free ability never enters this module; a listed ability
//! with targets looks for one candidate per target (`first_candidate`).

use core::mem::offset_of;

use gx_prog::spell::{Ability, Timing};
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::super::cast::candidates::{candidates, first_candidate};
use super::super::{Ctx, DecisionKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::target;

const OBJ: usize = offset_of!(CastFrame, obj);
const CURSOR: usize = offset_of!(CastFrame, cursor);
const N_TGT: usize = offset_of!(CastFrame, n_tgt);
const SEAT: usize = offset_of!(CastFrame, seat);
/// The ability's stack object (`modes` is unused by abilities).
pub(super) const STACK_OBJ: usize = offset_of!(CastFrame, modes);
/// A target code's operand: seat `s` is `s`, slot `i` is `i + 16`.
const SLOT_BASE: u32 = 16;

/// Whether `seat` may act at sorcery speed now (CR 307.5, 602.5d): its
/// own turn, a main phase and an empty stack.
pub(super) fn sorcery_now<G: GameStore>(g: &mut G, seat: u8) -> bool {
    let r = g.regions();
    let active = r
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, active))
        .copied()
        .unwrap_or(u8::MAX);
    let c = r.turn_plan.cursor;
    let main = c == super::super::step::id::MAIN1 || c == super::super::step::id::MAIN2;
    let empty = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty();
    active == seat && main && empty
}

/// Whether ability `ab` of the permanent in `slot` meets its timing and
/// has a legal candidate for every target now (CR 602.5d, 601.2c through
/// 602.2b). A target-free ability with instant timing costs one compare.
pub(super) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    if ab.effect.timing == Timing::Sorcery && !sorcery_now(cx.g, seat) {
        return false;
    }
    if ab.effect.targets.is_empty() {
        return true;
    }
    // The ability is not on the stack yet: only "another" bars the source.
    let src = cx.g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    });
    ab.effect
        .targets
        .iter()
        .all(|t| matches!(first_candidate(cx, t, u16::MAX, (seat, src)), Ok(Some(_))))
}

/// The frame's ability stack object.
pub(super) fn stack_obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    ObjRef::from_u32(cx.read(f.at as usize + STACK_OBJ, 4) as u32)
}

/// Whether target `cursor` is still to be chosen.
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let at = f.at as usize;
    cx.read(at + CURSOR, 1) < cx.read(at + N_TGT, 1)
}

/// The target decision's list: every legal candidate for the target at
/// the cursor, ascending (seats, then slots + 16), never the ability itself
/// (CR 115.5); the source only when the filter says "another". A view-pool
/// capacity stall is returned, so `step` counts it (D5).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind != DecisionKind::Choose || f.pc != super::stage::TARGETS {
        return Ok(());
    }
    let at = f.at as usize;
    let (src, seat) = (
        ObjRef::from_u32(cx.read(at + OBJ, 4) as u32),
        cx.read(at + SEAT, 1) as u8,
    );
    let i = cx.read(at + CURSOR, 1) as usize;
    let Some(ab) = super::frame_ability(cx, f) else {
        return Ok(());
    };
    let me = stack_obj(cx, f).slot;
    if let Some(spec) = ab.effect.targets.get(i) {
        candidates(cx, spec, me, (seat, src.to_u32()), |c| {
            sink.push(code(class::CHOOSE, c));
            true
        })?;
    }
    Ok(())
}

/// Answers a target decision: the chosen target is checked, written to
/// the stack object by `StackWord`, and the cursor moves on (CR 601.2c,
/// 602.2b).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if f.pc != super::stage::TARGETS || class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let (src, seat) = (
        ObjRef::from_u32(cx.read(at + OBJ, 4) as u32),
        cx.read(at + SEAT, 1) as u8,
    );
    let (i, n) = (cx.read(at + CURSOR, 1) as u8, cx.read(at + N_TGT, 1) as u8);
    let a = arg_of(action);
    let seats = cx.seats() as u32;
    // 115.5 through 602.2b: a listed candidate, never the ability itself.
    let me = stack_obj(cx, f).slot;
    if (a < SLOT_BASE && a >= seats) || a == SLOT_BASE + u32::from(me) {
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
    let spec = super::frame_ability(cx, f)
        .and_then(|ab| ab.effect.targets.get(usize::from(i)).copied())
        .ok_or(StepError::OutOfRange)?;
    let colours = target::source_colours(cx, src.to_u32())?;
    if !target::legal(cx, &spec, v, (seat, src.to_u32()), colours)? {
        return Err(StepError::OutOfRange);
    }
    let o = stack_obj(cx, f);
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::TARGETS, i, n));
    cx.emit_with(&ev, &[])?;
    cx.set(at + CURSOR, 1, u64::from(i) + 1)
}

/// CR 702.21a: pends ward triggers for any opponent-controlled ward permanent
/// targeted by the committed activated ability.
pub(super) fn on_commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<(), StepError> {
    let raw = cx.read(f.at as usize + STACK_OBJ, 4) as u32;
    if raw != 0 {
        crate::trigger::keyword::ward_on_targets(cx, ObjRef::from_u32(raw), seat)?;
    }
    Ok(())
}
