//! `gx-core::control::activate::sacrifice::cache`: the test of one ability that gives its
//! source up, over the supply of every other source, walked once a source (CR 601.2g,
//! 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{
    Bar, Ctx, GameStore, Met, StepError,
    potential::{SlotPot, chosen_ty, life_cost, merge_all},
    try_potential_into_without_life,
};
use crate::mana::{self, Supply};

/// Lazily-built [`SlotPot`] with a one-slot cache so testing all abilities of
/// one flexible sacrificing source computes "supply without `slot`" once in
/// O(1) instead of rescanning the battlefield per candidate (issue #805).
pub(super) struct SacCache {
    pot: SlotPot,
    built: bool,
    cached: Option<(u16, u32, Supply)>,
    /// What the walk of `cached` met; nothing when it was read off `pot`, whose sources
    /// then have no cost another permanent pays.
    pub(super) met: Met,
    pub(super) admit: u128,
    pub(super) tap_pay: Option<crate::control::cast::convoke::TapPay>,
}

impl SacCache {
    pub(super) const fn new(
        admit: u128,
        tap_pay: Option<crate::control::cast::convoke::TapPay>,
    ) -> Self {
        Self {
            pot: SlotPot::empty(),
            built: false,
            cached: None,
            met: Met::new(),
            admit,
            tap_pay,
        }
    }

    fn without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        bar: &Bar,
        extra_life: u32,
    ) -> Result<Supply, StepError> {
        if let Some((s, life, sup)) = self.cached
            && s == slot
            && life == extra_life
        {
            return Ok(sup);
        }
        if extra_life > 0 {
            let mut sup = Supply::of([0; gx_state::event::mana::CELLS]);
            try_potential_into_without_life(
                cx,
                seat,
                (
                    [Some(slot), bar.reserved()],
                    bar.lost.as_ref(),
                    bar.outer_reserved(),
                ),
                bar.spends(extra_life),
                (&mut sup, Some(&mut self.met), None),
            )?;
            self.cached = Some((slot, extra_life, sup));
            return Ok(sup);
        }
        if !self.built {
            self.pot.build(cx, seat, bar)?;
            self.built = true;
        }
        let sup = match self.pot.without_slot(cx, seat, slot, bar.lost.as_ref())? {
            Some(s) => s,
            None => {
                let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
                try_potential_into_without_life(
                    cx,
                    seat,
                    (
                        [Some(slot), bar.reserved()],
                        bar.lost.as_ref(),
                        bar.outer_reserved(),
                    ),
                    bar.spends(0),
                    (&mut s, Some(&mut self.met), None),
                )?;
                s
            }
        };
        self.cached = Some((slot, 0, sup));
        Ok(sup)
    }

    /// Whether the pool, what `ab` adds and the potential of every source
    /// but `slot` (with `ab`'s life cost subtracted) pay `total`: the test of
    /// an ability that gives `slot` up.
    pub(super) fn keeps_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        bar: &Bar,
        ab: &gx_prog::spell::Ability<'_>,
        total: &crate::cost::WidePips,
    ) -> Result<bool, StepError> {
        let mut s = self.without(cx, seat, slot, bar, life_cost(ab))?;
        let (chosen, snow, paid) = (
            chosen_ty(cx, slot),
            mana::slot_is_snow(&*cx.d, slot),
            ab.cost != [0; 8],
        );
        let mut added = [0u32; gx_state::event::mana::CELLS];
        // CR 106.1, 605.3a: units each of a colour picked as it resolves are
        // flexible units, as the potential reads them (`potential::each`);
        // `merge_all` reads no constant word from them.
        let each = super::super::potential::each::shape(ab, snow)
            .filter(|_| !gx_state::mutant::on("pay-window-each-unit-source-unread"));
        let mut words = [0u32; mana::COUPLED_WORDS];
        match &each {
            Some(e) if paid => {
                words[0] =
                    mana::coupled::flex_word(e.key, e.mask, e.n) | mana::coupled::INDEPENDENT;
            }
            Some(e) => {
                let units = [(e.key, e.mask); 8];
                let room = units
                    .get(..usize::from(e.n))
                    .is_some_and(|u| s.flex.push_buckets(u));
                if !room {
                    return Ok(false);
                }
            }
            None => merge_all(
                cx,
                if paid { &mut added } else { &mut s.cells },
                ab,
                seat,
                Some(slot),
                (chosen, snow),
            ),
        }
        // CR 605.1b: the sacrifice runs the "sacrifice" mana triggers that
        // hear it, and their mana is in the pool before the payment goes on.
        if super::super::costs::sacrifices_self(ab) {
            let into = if paid { &mut added } else { &mut s.cells };
            super::super::potential::manatrig::sacrifice_units(cx, seat, slot, into)?;
        }
        let own = super::super::potential::coupled::own_cost_admit(cx, slot)?;
        let ok = |s: &Supply, t: &crate::cost::WidePips| {
            if paid && words[0] != 0 {
                let a = (&ab.cost, &added, words);
                mana::coupled::pays_after_words(s, a, t, (self.admit, own))
            } else if paid {
                mana::coupled::pays_after(s, (&ab.cost, &added), t, (self.admit, own))
            } else {
                mana::pays(s, t, self.admit)
            }
        };
        if ok(&s, total) {
            return Ok(true);
        }
        let Some(cf) = self.tap_pay else {
            return Ok(false);
        };
        // What `ab`'s own cost takes is not there to tap for the spell.
        let gone = (!super::super::tap_cost::takes_others(ab)).then_some(slot);
        let gen_only = crate::control::cast::convoke::units_without(
            cx,
            cf,
            (seat, self.admit),
            (Some(slot), gone),
            &mut s,
        )?;
        let mut t = *total;
        t.generic = t.generic.saturating_sub(u16::from(gen_only));
        Ok(ok(&s, &t))
    }
}
