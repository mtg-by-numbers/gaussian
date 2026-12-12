//! `gx-core::control::activate::potential::convert`: a mana ability whose cost
//! taps another untapped permanent, when every permanent left for that cost is
//! a mana source the walk already counted (CR 605.1a, 601.2g, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Tapping a counted source for the cost spends that source's own mana, so the
//! tapped source's unit leaves the supply and the ability's unit takes its
//! place: the count is the same and the colour is the ability's. Only a leg of
//! one permanent is read: a leg of more takes out more than it adds.

use gx_prog::spell::leg;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::slot::{self, SlotMana};
use super::super::{Ctx, GameStore, StepError, mana_mask};
use super::{Budget, Pools, STARVED, has_tap_leg, set_bit};
use crate::control::activate::bar::Lost;
use crate::control::activate::{SLOT_WORDS, bits, costs, plain};
use crate::mana::Supply;

/// Counts each tap-leg ability `budget` found without a free helper, taking
/// one counted source's unit out of `s` for its cost.
#[cold]
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<(), StepError> {
    let (starved, n) = (budget.starved, usize::from(budget.n_starved));
    for &slot in starved.get(..n.min(STARVED)).unwrap_or(&[]) {
        let prog = cx.env.derive.prog;
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let mut mask = 0u64;
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if plain::ability_in(&*cx.d, prog, at, slot, i).is_some_and(|(a, _)| has_tap_leg(&a)) {
                mask |= 1u64 << i;
            }
        }
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, mask.trailing_zeros() as u8)
        else {
            continue;
        };
        let Some(l) = ab.costs.iter().find(|l| l.kind == leg::TAP_UNTAPPED) else {
            continue;
        };
        if l.n != 1 || !budget.can_tap_self(slot) {
            continue;
        }
        let (pools, skip) = (budget.pools.unwrap_or(Pools::EMPTY), budget.skip);
        let who: costs::Who = (
            seat,
            slot,
            costs::removes_self(&ab),
            None,
            ab.tap.then_some(slot),
        );
        let mut cands = [0u32; SLOT_WORDS];
        costs::each_unordered(cx, l, who, |c| {
            let starved_c = starved
                .get(..n.min(STARVED))
                .is_some_and(|v| v.contains(&c));
            if !starved_c
                && !pools.excluded(lost, skip, l.kind, slot, c)
                && let Some(w) = cands.get_mut(usize::from(c) / 32)
            {
                *w |= 1 << (c % 32);
            }
            true
        });
        for c in bits(&cands) {
            let keeps = gx_state::mutant::on("tap-cost-source-keeps-mana");
            if !keeps && !take_out(cx, seat, c, s)? {
                continue;
            }
            set_bit(&mut budget.pools.get_or_insert(Pools::EMPTY).tapped, c);
            budget.converting = true;
            let r = slot::source_with_want(cx, seat, slot, mask, lost, budget, s);
            budget.converting = false;
            r?;
            break;
        }
    }
    Ok(())
}

/// Takes the one unit `c` counted out of `s`; `false` when `c` counted none
/// or a shape this does not take out.
fn take_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    c: u16,
    s: &mut Supply,
) -> Result<bool, StepError> {
    Ok(match slot::slot_mana(cx, seat, c, u128::MAX)? {
        SlotMana::SingleFixed { key } => slot::unmerge_unit(&mut s.cells, key),
        SlotMana::SingleFlex { key, mask } => s.flex.remove_one(key, mask),
        SlotMana::None | SlotMana::Multi(_) => false,
    })
}
