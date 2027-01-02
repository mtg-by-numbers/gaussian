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
use super::{Ctx, GameStore, StepError, code_of, controller, run, splice, targets_of, targets_run};
use crate::legal::{Sink, class, code};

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

/// Each legal target for `spec` of the object `o` but the one it has, `now`: judged for `by`. One that left is a new
/// object (CR 400.7), so what `now` was is another target.
fn others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spec, now): (ObjRef, &Target, u32),
    by: u8,
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    // Engine point (CR 400.7): wrong, the object in the slot is still the one that left it.
    let now = match gx_state::mutant::on("change-reads-the-slot") && now >= crate::exec::SEAT_LIMIT
    {
        true => Some(super::SLOT_BASE + u32::from(ObjRef::from_u32(now).slot)),
        false => code_of(cx.g, now),
    };
    candidates(cx, spec, o.slot, (by, 0), |c| now == Some(c) || each(c))
}

/// Whether the one target of `o`, a place's or a run's pick, can become another legal target (CR 115.7a).
pub(super) fn another<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(spell) = super::spell_of(cx.g, prog, o.slot) else {
        return Ok(false);
    };
    let by = judge_seat(cx, o, seat);
    let mut any = false;
    let (ts, n) = targets_run(cx.g, o);
    for (i, &now) in ts
        .iter()
        .enumerate()
        .take(n)
        .filter(|(_, v)| **v != UNCHOSEN)
    {
        any = true;
        let mut found = false;
        if let Some(can) = run::another(cx, (o, &spell), i, by)? {
            found = can;
        } else if let Some(spec) = splice::spec_at(cx.g, prog, o, Some(&spell), i) {
            others(cx, (o, &spec, now), by, |_| {
                found = true;
                false
            })?;
        }
        if !found {
            return Ok(false);
        }
    }
    Ok(any)
}

/// The target decision at place `i` of `o`: every other legal target (CR 115.7a), or
/// `DONE` alone for a place that was left unchosen. A run's picks are [`run::enumerate`]'s.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell): (ObjRef, &Spell<'_>),
    seat: u8,
    i: usize,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let spec = splice::spec_at(cx.g, prog, o, Some(spell), i);
    let now = targets_of(cx.g, o, i + 1).get(i).copied();
    let Some((now, spec)) = now.filter(|&v| v != UNCHOSEN).zip(spec) else {
        sink.push(upto::DONE);
        return Ok(());
    };
    let by = judge_seat(cx, o, seat);
    others(cx, (o, &spec, now), by, |c| {
        sink.push(code(class::CHOOSE, c));
        true
    })
}
