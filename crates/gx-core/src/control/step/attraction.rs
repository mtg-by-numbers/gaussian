//! `gx-core::control::step::attraction`: the precombat-main turn-based action that rolls to visit the active
//! player's Attractions (CR 703.4g, 505.5), after the lore counters.
//!
//! Two stages of the `Step` frame. [`pc::VISIT`] rolls one six-sided die, a `Chance` row through `act`, so what
//! replaces or changes a roll applies (CR 706.2). The final result waits in the frame's `sba` byte, which only a
//! cleanup and a draw step read; a roll that waits in a `Replace` frame leaves it there as it is done
//! ([`settled`]). [`pc::VISITED`] writes the acts of the roll and the visits (`exec::attraction::visits`).
//! Cost: one flag test per precombat main phase in a program without Attractions.

use core::mem::offset_of;
use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::d04_control_stack::FrameStep;
use gx_view::derive::ViewId;
use gx_view::repl_index::chance;

use super::{Ctx, GameStore, StepError, act_error, pc, propose, stage};
use crate::act::Acted;
use crate::act::shuffle::Via;
use crate::control::{FrameKind, FrameRef};
use crate::exec::attraction;

/// Where one more than the result of the roll waits, 0 for no roll: a cleanup's byte. An effect can make the result 0
/// (CR 706.2), and that is a roll.
const RESULT: usize = offset_of!(FrameStep, sba);
/// The faces of the die (CR 701.52a).
const SIDES: u32 = 6;

/// What the active player's precombat main phase goes to after its lore counters: [`pc::VISIT`] in a game with
/// Attractions, `here` being whether that player is still in it, else priority.
#[inline]
pub(super) fn after_lore<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    here: bool,
) -> u16 {
    // Engine point (CR 703.4g): wrong, nobody rolls to visit as the phase begins.
    let skipped = || gx_state::mutant::on("no-roll-to-visit-each-turn");
    if here && gx_view::attraction::any(cx.env.derive.prog) && !skipped() {
        pc::VISIT
    } else {
        pc::PRIORITY
    }
}

/// One die of the game's chance source.
fn draw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<u32, StepError> {
    if C::FLAG != SourceFlag::Rng {
        return (cx.env.chance.chance(Purpose::Die, SIDES)).map_err(StepError::Chance);
    }
    // The generator is read from a copy and the fold checks the same value (03 "Randomness").
    let state = Xoshiro256::from_bytes(&cx.g.regions().header.rng)
        .ok_or(StepError::Emit(gx_state::event::EmitError::Unseeded))?;
    (Rng::new(state).chance(Purpose::Die, SIDES)).map_err(StepError::Chance)
}

/// [`pc::VISIT`] (CR 703.4g): seat `a` rolls if it controls an Attraction.
#[cold]
#[inline(never)]
pub(super) fn roll<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: u8,
) -> Result<(), StepError> {
    cx.set_pc(f, pc::PRIORITY)?;
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    // Engine point (CR 703.4g): wrong, a player without Attractions rolls too.
    let forced = gx_state::mutant::on("rolls-to-visit-without-attractions");
    if !attraction::controls(cx.g, cx.d, prog, a) && !forced {
        return Ok(());
    }
    cx.set_pc(f, pc::VISITED)?;
    let x = draw(cx)?;
    let rows = [Event::chance(0, Purpose::Die, SIDES, x, C::FLAG).with_seat(a)];
    let mut last = crate::exec::arith::ChanceObs::default();
    let env = &mut *cx.env;
    let via = Via::new(&mut *env.chance);
    let p = crate::act::Proposal {
        events: &rows,
        own: &[],
        payload: &[],
    };
    let work = (p, Some(&via as _));
    match crate::act::act_shuffled::<J, L, G, _>(
        cx.g,
        cx.d,
        cx.log,
        &mut env.derive,
        work,
        &mut last,
    ) {
        Ok(Acted::Done { .. }) => match last.last() {
            Some(ev) => keep(cx, f, &ev),
            None => Ok(()),
        },
        Ok(Acted::Suspended { .. }) => Ok(()),
        Err(e) => Err(act_error(e, f)),
    }
}

/// Keeps the result of the roll `ev` for [`visit`].
fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    ev: &Event,
) -> Result<(), StepError> {
    let mut n = chance::result(ev);
    // Engine point (CR 701.52a): wrong, the number on the die is read, not the result.
    if gx_state::mutant::on("visit-reads-the-roll-as-drawn") {
        n = ev.b + 1;
    }
    // A result below 0 is kept as 0: no Attraction has either lit up, and nothing that hears a roll tells them apart.
    let n = (n as i32).clamp(0, i32::from(u8::MAX) - 1) as u64;
    cx.set(usize::from(f) + RESULT, 1, n + 1)
}

/// A roll that waited in a `Replace` frame is done, with `ev` as its last row: when the frame below is a `Step`
/// frame that rolled to visit, the result is kept there (`replace::chance::settle`).
pub(crate) fn settled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: FrameRef,
    ev: Option<&Event>,
) -> Result<(), StepError> {
    match ev {
        Some(ev) if top.kind == FrameKind::Step && top.pc == pc::VISITED => keep(cx, top.at, ev),
        _ => Ok(()),
    }
}

/// [`pc::VISITED`] (CR 701.52a, 706.2): the roll and what it visits, for seat `a`; nothing for a roll that was
/// ignored (CR 706.6).
#[cold]
#[inline(never)]
pub(super) fn visit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: u8,
) -> Result<(), StepError> {
    cx.set_pc(f, pc::PRIORITY)?;
    let at = usize::from(f) + RESULT;
    let Some(result) = (cx.read(at, 1) as u32).checked_sub(1) else {
        return Ok(());
    };
    cx.set(at, 1, 0)?;
    // Engine point (CR 706.2): wrong, a roll whose result is 0 is no roll.
    if result == 0 && gx_state::mutant::on("a-result-of-zero-is-no-roll") {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    // CR 706.1: whoever hears dice rolled hears this roll.
    let rolled = Event::new(K::Act, 0)
        .with_cause(act_kind::ROLLED)
        .with_seat(a)
        .with_b(result);
    stage(cx, 0, rolled)?;
    let mut n = 1;
    let staged = &mut *cx.env.staged;
    attraction::visits::<G, StepError>(cx.g, cx.d, prog, (a, result), &mut |ev| {
        *staged.get_mut(n).ok_or_else(|| super::full(n))? = ev;
        n += 1;
        Ok(())
    })?;
    propose(cx, f, n)?;
    Ok(())
}
