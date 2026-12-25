//! `gx-core::control::cast::must`: "change the target of target spell with a single target"
//! (CR 115.7a). The target becomes another legal target of the player's choice; the one it
//! has is no answer, and with no other legal target it stays, even if it is illegal by now.
//!
//! The object has one target (CR 115.9a), so one place of its targets run is asked; the
//! places left unchosen as it was cast stay unchosen.

use gx_prog::spell::{Spell, Target};
use gx_state::event::stack_word::UNCHOSEN;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::candidates::{candidates, upto};
use super::{Ctx, GameStore, SLOT_BASE, StepError, controller, splice, targets_of};
use crate::legal::{Sink, class, code};

/// The answer code of the target at place `i` of `o`, `None` when none was chosen there.
fn held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    i: usize,
) -> Option<u32> {
    let v = *targets_of(cx.g, o, i + 1).get(i)?;
    if v == UNCHOSEN {
        None
    } else if v < crate::exec::SEAT_LIMIT {
        Some(v)
    } else {
        Some(SLOT_BASE + u32::from(ObjRef::from_u32(v).slot))
    }
}

/// The seat whose legality rules judge `o`'s new target (CR 115.7a, 112.2): `o`'s own
/// controller, never the player `seat` who changes it.
fn judge_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> u8 {
    // Engine point (CR 115.7a): judge targets for the player changing them, not the spell's controller.
    if gx_state::mutant::on("must-change-judges-changers-controller") {
        seat
    } else {
        controller(cx.g, o)
    }
}

/// Each legal target for `spec` of the object `o` but the one it has, `now`: judged for `by`.
fn others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spec, now): (ObjRef, &Target, u32),
    by: u8,
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    candidates(cx, spec, o.slot, (by, 0), |c| c == now || each(c))
}

/// Whether the one target of `o` can become another legal target (CR 115.7a).
pub(super) fn another<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let spell = super::spell_of(cx.g, prog, o.slot);
    let by = judge_seat(cx, o, seat);
    let mut any = false;
    for i in 0..8 {
        let Some(now) = held(cx, o, i) else { continue };
        any = true;
        let Some(spec) = splice::spec_at(cx.g, prog, o, spell.as_ref(), i) else {
            return Ok(false);
        };
        let mut found = false;
        others(cx, (o, &spec, now), by, |_| {
            found = true;
            false
        })?;
        if !found {
            return Ok(false);
        }
    }
    Ok(any)
}

/// The target decision at place `i` of `o`: every other legal target (CR 115.7a), or
/// `DONE` alone for a place that was left unchosen.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    seat: u8,
    i: usize,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let spec = splice::spec_at(cx.g, prog, o, Some(spell), i);
    let Some((now, spec)) = held(cx, o, i).zip(spec) else {
        sink.push(upto::DONE);
        return Ok(());
    };
    let by = judge_seat(cx, o, seat);
    others(cx, (o, &spec, now), by, |c| {
        sink.push(code(class::CHOOSE, c));
        true
    })
}
