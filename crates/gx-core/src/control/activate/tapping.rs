//! `gx-core::control::activate::tapping`: automatic payment's last step, a mana
//! ability whose only cost past `{T}` taps other untapped permanents (CR 605.1a,
//! 601.2g, 602.2b, 118.3, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment", rule 5.
//!
//! The listing counts such an ability (`potential::legs`), so a cast may be
//! payable only through it. This step only finds the ability: the lowest slot
//! and index that is ready, adds constant mana, costs nothing else and keeps the
//! total payable. It never picks the permanents the cost taps: the activation
//! does not carry [`super::flag::AUTO`], so the cost decision is posed
//! (owner question #4440). What the order does is what it can: the caller
//! first taps the mechanical sources the rest of the total needs, so they are no
//! candidates of the tap (CR 118.10).

use gx_prog::spell::{Ability, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Bar, Ctx, GameStore, StepError, ability_of, costs,
    potential::{chosen_ty, free, life_cost, merge_all},
    try_potential_into_bar, try_potential_into_without_life, try_ready, walk,
};
use crate::control::cast::autopay::pure_ops_admit;
use crate::mana::{self, Supply};

/// Whether the only leg of `ab` is a tap of untapped permanents.
fn only_taps(ab: &Ability<'_>) -> bool {
    ab.cost == [0; 8]
        && !ab.costs.is_empty()
        && ab.costs.iter().all(|l| l.kind == leg::TAP_UNTAPPED)
}

/// The next tap-other mana ability the rule activates (module doc): the pool,
/// what the ability adds and what every other source can still add pay `total`.
pub(crate) fn try_first_tapping<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    let total = total.wide();
    let mut full = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_bar(cx, seat, &bar, &mut full)?;
    if !mana::pays(&full, &total, admit) {
        return Ok(None);
    }
    let mut pick: Option<(u16, u8)> = None;
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if !(ab.mana
                && only_taps(&ab)
                && free(&ab)
                && pure_ops_admit(&ab, admit) != 0
                && life_cost(&ab) == 0
                && !bar.bars(slot, &ab)
                && try_ready(cx, seat, slot, &ab, true)?
                && bar.outer_reserved().is_none_or(|g| {
                    costs::payable_without(cx, seat, slot, &ab, (Some(g), None), 0)
                }))
            {
                continue;
            }
            // The source's own `{T}` is spent: what the others add, and this adds.
            let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
            let gone = if ab.tap { Some(slot) } else { None };
            try_potential_into_without_life(
                cx,
                seat,
                (
                    [gone, bar.reserved()],
                    bar.lost.as_ref(),
                    bar.outer_reserved(),
                ),
                bar.spends(0),
                (&mut s, None, None),
            )?;
            let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
            merge_all(cx, &mut s.cells, &ab, seat, Some(slot), src);
            if mana::pays(&s, &total, admit) {
                pick = Some((slot, i));
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    Ok(pick)
}
