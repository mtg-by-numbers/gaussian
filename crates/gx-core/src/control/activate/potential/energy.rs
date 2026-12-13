//! `gx-core::control::activate::potential::energy`: the energy counters a
//! walk may commit to `PAY_ENERGY` mana abilities (CR 107.14, 118.3, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Cost: [`spend`] is the one pass over an ability's legs the life cost
//! already made, so an ability with no energy leg takes no new work; the
//! budget reads the seat row only when an energy cost is seen.

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore};

/// Total life and total energy cost of `ab`'s fixed `leg::LIFE` and
/// `PAY_ENERGY` legs, in the one pass `life_cost` already makes (CR 118.3,
/// 107.14): an ability with neither leg pays nothing extra for the energy.
#[inline]
pub(crate) fn spend(ab: &Ability<'_>) -> (u32, u32) {
    ab.costs.iter().fold((0u32, 0u32), |(life, energy), l| {
        let n = u32::from(l.n);
        match l.kind {
            gx_prog::spell::leg::LIFE => (life.saturating_add(n), energy),
            gx_prog::spell_legs::PAY_ENERGY => (life, energy.saturating_add(n)),
            _ => (life, energy),
        }
    })
}

/// Energy counters a walk may commit to `PAY_ENERGY` mana abilities, drawn
/// from the one count the seat has (CR 118.10, 107.14), read lazily on the
/// first energy-cost ability seen.
#[derive(Clone, Copy)]
pub(super) struct EnergyBudget {
    /// Counters an ability's own cost has already claimed (CR 118.10).
    spent: u32,
    rem: Option<u32>,
    pub(super) touched: bool,
}

impl EnergyBudget {
    #[inline]
    pub(super) const fn new(spent: u32) -> Self {
        Self {
            spent,
            rem: None,
            touched: false,
        }
    }

    /// Whether `cost` more counters are left (a zero cost always fits).
    #[inline]
    pub(super) fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        cost: u32,
    ) -> bool {
        if cost == 0 {
            return true;
        }
        self.touched = true;
        let rem = *self.rem.get_or_insert_with(|| {
            cx.g.regions()
                .seats
                .get(seat as usize)
                .map_or(0, |s| u32::from(s.energy).saturating_sub(self.spent))
        });
        // Engine point (CR 118.10): wrong, each land is judged on its own.
        cost <= rem || gx_state::mutant::on("energy-budget-ignored")
    }

    #[inline]
    pub(super) fn charge(&mut self, cost: u32) {
        if let Some(r) = self.rem.as_mut().filter(|_| cost > 0) {
            *r = r.saturating_sub(cost);
        }
    }
}
