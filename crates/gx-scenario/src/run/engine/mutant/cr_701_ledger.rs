// group: Cr701Ledger + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_701_ledger`: a wrong engine of its
//! own for each of the CR 701 ids whose only kill belonged to a neighbour id
//! (#4806). Each row names exactly one id and the scenario stem it must fail.
//! Store breaks run in the `after` hook, routine breaks in `text` (only where
//! no real card shows the rule), engine points in `gx-core` behind
//! `gx_state::mutant::on("name")` (debug builds only).

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, Pos, status};

group! {
    Cr701Ledger;
    /// An activated ability's costs are paid but it never goes on the stack (CR 701.2a).
    ActivationNotOnStack,
    /// A cast spell goes on the stack with its costs unpaid: the pool is refunded (CR 701.5a).
    CastNotPaid,
    /// A cast card skips the stack and enters the battlefield (CR 701.5b).
    CastWithoutStack,
    /// A created token is put into exile, not onto the battlefield (CR 701.7a).
    TokenCreatedExiled,
    /// A nonland card played from a hand enters the battlefield as a land
    /// would and uses the land play (CR 701.18b).
    PlayNonlandAsLand,
    /// A converted permanent is a new object: its marked damage is gone (CR 701.28c).
    ConvertNewObject,
    /// Bolster picks the creature with the greatest toughness (CR 701.39a).
    BolsterGreatestToughness,
    /// Support puts a counter on its first target only (CR 701.41a).
    SupportFirstTargetOnly,
    /// Adapt adds its counters even with a +1/+1 counter present (CR 701.46a).
    AdaptIgnoresCounters,
    /// A connive counter is put for any discard, a land too (CR 701.50a).
    ConniveCountsEveryDiscard,
    /// A villainous choice performs both options (CR 701.55a).
    VillainousBothOptions,
    /// Exchanging life totals: the higher total does not lose (CR 701.12c).
    ExchangeLifeHigherKeeps,
    /// A card put on top of a library goes to the bottom (CR 701.24g).
    TopPositionGoesToBottom,
    /// Surveil keeps the cards on top in the order looked at (CR 701.25a).
    SurveilIgnoresTopOrder,
    /// A round of seats starts at seat 0, not the specified player (CR 701.38a).
    EachSeatFromSeatZero,
    /// An exerted permanent never untaps again (CR 701.43a).
    ExertNeverClears,
    /// A cloaked card has no ward (CR 701.58a).
    CloakHasNoWard,
    /// Healing some damage removes one more than asked (CR 701.69a).
    HealRemovesOneMore,
    /// Healing more than is marked heals nothing (CR 701.69a).
    HealOverhealRemovesNothing,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExchangeLifeHigherKeeps, "exchange-life-higher-keeps"),
    (M::TopPositionGoesToBottom, "top-position-goes-to-bottom"),
    (M::SurveilIgnoresTopOrder, "surveil-ignores-top-order"),
    (M::EachSeatFromSeatZero, "each-seat-from-seat-zero"),
    (M::ExertNeverClears, "exert-never-clears"),
    (M::CloakHasNoWard, "cloak-has-no-ward"),
    (M::HealRemovesOneMore, "heal-removes-one-more"),
    (M::HealOverhealRemovesNothing, "heal-overheal-removes-nothing"),
];

/// No row is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ActivationNotOnStack, &["701.2a"], &["activate-puts-the-ability-on-the-stack-and-pays"]),
    (M::CastNotPaid, &["701.5a"], &["cast-takes-a-card-to-the-stack-and-pays"]),
    (M::CastWithoutStack, &["701.5b"], &["cast-takes-a-card-to-the-stack-and-pays"]),
    (M::TokenCreatedExiled, &["701.7"], &["a-treasure-token-sacrifices-for-mana"]),
    (M::PlayNonlandAsLand, &["701.18b"], &["play-a-card-as-a-land-or-a-spell"]),
    (M::ConvertNewObject, &["701.28c"], &["convert-turns-the-same-object-over"]),
    (M::BolsterGreatestToughness, &["701.39a"], &["bolster-counters-go-on-the-least-toughness-creature"]),
    (M::SupportFirstTargetOnly, &["701.41a"], &["support-puts-a-counter-on-each-of-up-to-n-other-creatures"]),
    (M::AdaptIgnoresCounters, &["701.46a"], &["adapt-adds-counters-only-with-none"]),
    (M::ConniveCountsEveryDiscard, &["701.50a"], &["connive-draws-discards-then-counts-a-nonland"]),
    (M::VillainousBothOptions, &["701.55a"], &["a-villainous-choice-is-faced-one-seat-at-a-time"]),
    (M::ExchangeLifeHigherKeeps, &["701.12c"], &["exchange-life-totals-meets-in-the-middle"]),
    (M::TopPositionGoesToBottom, &["701.24g"], &["a-found-card-put-on-top-after-the-shuffle-is-on-top"]),
    (M::SurveilIgnoresTopOrder, &["701.25a"], &["surveil-puts-the-chosen-cards-into-the-graveyard"]),
    (M::EachSeatFromSeatZero, &["701.38a"], &["a-vote-goes-round-in-turn-order"]),
    (M::ExertNeverClears, &["701.43a"], &["an-exerted-creature-does-not-untap-next-turn"]),
    (M::CloakHasNoWard, &["701.58a"], &["cloak-puts-the-top-card-face-down-with-ward"]),
    (M::HealRemovesOneMore, &["701.69a"], &["healing-some-damage-removes-only-that-much-marked-damage"]),
    (M::HealOverhealRemovesNothing, &["701.69a"], &["healing-more-than-is-marked-removes-all-marked-damage"]),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::ActivationNotOnStack, "gx-core::control::activate"),
    (M::CastNotPaid, "gx-core::control::cast"),
    (M::CastWithoutStack, "gx-core::control::cast"),
    (M::TokenCreatedExiled, "gx-state::event"),
    (M::PlayNonlandAsLand, "gx-core::legal"),
    (M::ConvertNewObject, "gx-core::replace"),
    (M::BolsterGreatestToughness, "gx-core::exec"),
    (M::SupportFirstTargetOnly, "gx-core::exec"),
    (M::AdaptIgnoresCounters, "gx-core::exec"),
    (M::ConniveCountsEveryDiscard, "gx-core::exec"),
    (M::VillainousBothOptions, "gx-core::control::choose"),
    (M::ExchangeLifeHigherKeeps, "event"),
    (M::TopPositionGoesToBottom, "gx-state::event"),
    (M::SurveilIgnoresTopOrder, "gx-core::exec"),
    (M::EachSeatFromSeatZero, "gx-core::control::choose"),
    (M::ExertNeverClears, "gx-core::exec"),
    (M::CloakHasNoWard, "event"),
    (M::HealRemovesOneMore, "gx-core::exec::obj_ops"),
    (M::HealOverhealRemovesNothing, "gx-core::exec::obj_ops"),
];

/// The `after` hook reads the slots as they were; `before` saves the pools.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, true)
}

/// Replaces the routine part `from` with `to`, or `None` when it is absent.
fn part(t: &str, from: &str, to: &str) -> Option<String> {
    let mut hit = false;
    let parts: Vec<String> = t
        .split(';')
        .map(|s| {
            if s.trim() == from {
                hit = true;
                format!(" {to}")
            } else {
                s.to_string()
            }
        })
        .collect();
    hit.then(|| parts.join(";"))
}

/// Gives back the pools a cast spent, once a spell has gone on the stack.
fn refund<G: Layout>(g: &mut Game<G>, b: &super::Before, pools: &[[u8; 64]]) {
    let stack = zone::stack(g.n());
    let cast = (g.g.regions().slots.iter().zip(&b.slots)).any(|(a, o)| a.zone == stack && o.zone != stack);
    if !cast {
        return;
    }
    for (seat, p) in pools.iter().enumerate() {
        if let Some(s) = g.g.regions().seats.get_mut(seat) {
            s.mana_pool = *p;
        }
        g.touched(None, Some(seat), gx_state::event::facet::POOL);
    }
}

impl M {
    /// The store breaks of the slot-moving wrong engines, after an action.
    fn break_slots<G: Layout>(self, g: &mut Game<G>, b: &super::Before) -> Result<(), Refusal> {
        let n = g.n();
        let (bf, stack) = (zone::battlefield(n), zone::stack(n));
        let hand = |z: u8| (0..n).any(|s| zone::hand(s) == z);
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            let created = old.zone == zone::NONE;
            let to = match self {
                M::ActivationNotOnStack if created && now.zone == stack => Some(zone::exile(n)),
                M::CastWithoutStack | M::PlayNonlandAsLand
                    if now.zone == stack && hand(old.zone) =>
                {
                    Some(bf)
                }
                M::TokenCreatedExiled
                    if created && now.zone == bf && now.status & status::TOKEN != 0 =>
                {
                    Some(zone::exile(n))
                }
                _ => None,
            };
            if let Some(to) = to {
                g.move_slot_dirty(i, now.zone, to, Pos::Top)?;
                if self == M::PlayNonlandAsLand
                    && let Some(x) = g.g.regions().seats.get_mut(usize::from(now.owner()))
                {
                    x.lands_played = x.lands_played.saturating_add(1);
                }
            }
            let flipped = (old.status ^ now.status) & status::TRANSFORMED != 0;
            if self == M::ConvertNewObject && flipped && now.zone == bf && now.damage != 0 {
                g.write_slot(i, |s| s.damage = 0);
            }
        }
        Ok(())
    }
}

impl super::hooks::Hooks for M {
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<gx_prog::op::Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn std::any::Any>> {
        (self == M::CastNotPaid).then(|| {
            let pools: Vec<[u8; 64]> = g.g.regions().seats.iter().map(|s| s.mana_pool).collect();
            Box::new(pools) as Box<dyn std::any::Any>
        })
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        self.break_slots(g, b)?;
        if self == M::CastNotPaid
            && let Some(pools) = saved.and_then(|s| s.downcast_ref::<Vec<[u8; 64]>>())
        {
            refund(g, b, pools);
        }
        Ok(())
    }

    fn text(self, t: &str) -> Option<String> {
        match self {
            M::BolsterGreatestToughness => part(t, "MIN r1, r1, r2", "MAX r1, r1, r2")
                .and_then(|s| part(&s, "LOAD r1, #999", "LOAD r1, #0")),
            M::SupportFirstTargetOnly => part(t, "ADD_COUNTERS r1, #1, #1", "ADD_COUNTERS r1, #1, #0"),
            M::AdaptIgnoresCounters => part(t, "JUMP_IF r1, #3", "JUMP_IF r1, #2"),
            M::ConniveCountsEveryDiscard => part(t, "SUB r5, r3, r4", "SUB r5, r3, #0"),
            M::VillainousBothOptions => part(t, "JUMP #6", "JUMP #5"),
            _ => None,
        }
    }
}
