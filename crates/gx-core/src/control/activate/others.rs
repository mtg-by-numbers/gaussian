//! `gx-core::control::activate::others`: an ability any player may activate
//! (CR 602.2; `gx_prog::spell::Ability::any_player`), listed and admitted for
//! a seat that does not control its source.
//!
//! The activator, not the controller, pays the cost and controls the ability
//! on the stack (CR 602.2a, 113.8: `identity::stack_controller` and the
//! frame's seat). Only a stack ability is offered (the compile refuses a mana
//! ability that any player may activate), and `activator`'s priority and
//! payments are the ordinary ones: [`super::try_ready_in`] runs for the
//! activator.
//!
//! Cost: a program with none pays the one bool `Env::any_player`, read once
//! when the environment is built. With some, every function here is out of
//! line and cold: one walk over each other seat's non-mana activators per
//! priority listing, and a failed controller test of an admission re-tested
//! once.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, ViewId};

use super::{Afford, ability_of, operand, try_ready_in, walk};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Held, Sink, class, code};

/// Engine point: only the controller is offered (wrong, CR 602.2).
fn controller_only() -> bool {
    gx_state::mutant::on("any-player-controller-only")
}

/// Whether `seat` may activate ability `i` of the permanent in `slot`,
/// by the controller test of [`super::try_may_activate`] or, for an ability
/// any player may activate, by being any seat (CR 602.2).
#[inline]
pub(super) fn may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
) -> Result<bool, StepError> {
    if super::try_may_activate(cx, seat, slot)? {
        return Ok(true);
    }
    if !cx.env.any_player {
        return Ok(false);
    }
    admits(cx, slot, i)
}

/// [`may_activate`] past the controller test: the permanent in `slot` is on
/// the battlefield, phased in and with its abilities, and ability `i` is one
/// any player may activate.
#[cold]
#[inline(never)]
fn admits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    i: u8,
) -> Result<bool, StepError> {
    if controller_only() {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let on = r
        .slots
        .get(usize::from(slot))
        .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0);
    let v = cx.d.view();
    let kept = chars::get(&v, usize::from(slot)).is_some_and(|e| {
        (e.flags & ch_flag::LOST_ALL == 0 || e.granted != 0) && !chars::cant_activate_of(&e)
    });
    if !(on && kept) {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    Ok(ability_of(cx.g, &*cx.d, prog, slot, i).is_some_and(|ab| ab.any_player && !ab.mana))
}

/// Fills `held` with the codes of `seat`'s activations of abilities any
/// player may activate whose sources other seats control, in operand order
/// (CR 602.2); `Ok(false)` when they do not fit, and `held` is then reset.
pub(super) fn try_collect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    held: &mut Held,
) -> Result<bool, StepError> {
    let fit = walk_others(cx, seat, &mut |c| held.insert(c))?;
    if !fit {
        *held = Held::new();
    }
    Ok(fit)
}

/// Appends the same codes to `sink` in seat order, for a hold that overflowed.
pub(super) fn try_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    walk_others(cx, seat, &mut |c| sink.push(c)).map(|_| ())
}

/// Calls `push` with each code of an ability any player may activate that
/// `seat` may activate now and another seat controls; `Ok(false)` when
/// `push` stopped the walk.
fn walk_others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    push: &mut dyn FnMut(u32) -> bool,
) -> Result<bool, StepError> {
    if controller_only() {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let mask = (!chars::copies(cx.d.view().ce_orders))
        .then(|| prog.card_masks().map(|m| m.any_player))
        .flatten();
    let seats = cx.g.regions().n;
    let mut af = Afford::new();
    let mut more = true;
    for other in (0..seats)
        .filter_map(|o| u8::try_from(o).ok())
        .filter(|&o| o != seat)
    {
        walk(cx, other, false, true, |cx, slot, mut want| {
            if let Some(bits) = mask
                && cx
                    .g
                    .regions()
                    .slots
                    .get(usize::from(slot))
                    .is_some_and(|s| !gx_view::ce::part::CardMasks::has(bits, s.card))
                && chars::grants_at(cx.d.view().chars, usize::from(slot)).1 == 0
            {
                return Ok(true);
            }
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                    break;
                };
                if ab.any_player
                    && !ab.mana
                    && try_ready_in(cx, seat, slot, &ab, false, &mut af, i.saturating_add(1))?
                    && !push(code(class::ACTIVATE, operand(slot, i)))
                {
                    more = false;
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
        if !more {
            break;
        }
    }
    Ok(more)
}
