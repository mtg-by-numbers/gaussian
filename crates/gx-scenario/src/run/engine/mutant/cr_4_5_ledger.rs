// group: Cr45Ledger + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_4_5_ledger`: a wrong engine of its own
//! for each of the sections 4 and 5 of the CR ids whose only kill belonged to a neighbour id
//! (#4806). Each row names exactly one id. Store breaks run in the `after` hook;
//! engine points sit in `gx-core` behind `gx_state::mutant::on("name")`
//! (debug builds only).

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, ZoneKind};

group! {
    Cr45Ledger;
    /// An instant or sorcery card moved onto the battlefield enters it (CR 400.4a).
    SpellCardEnters,
    /// A command-zone object put into the command zone keeps its identity (CR 400.10).
    CommandSameZoneKeeps,
    /// A seat's own hand is known to no seat, its holder included (CR 402.3).
    HandUnknownToHolder,
    /// An attack declaration never opens its mana window (CR 508.1i).
    AttackNoManaWindow,
    /// An attack declaration's locked cost is never taken from the pool (CR 508.1j).
    AttackCostUnpaid,
    /// A block declaration never opens its mana window (CR 509.1e).
    BlockNoManaWindow,
    /// A block declaration's locked cost is never taken from the pool (CR 509.1f).
    BlockCostUnpaid,
    /// A block whose cost was paid in full is rolled back as if it could not
    /// be paid (CR 509.1f).
    BlockPaidRolledBack,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SpellCardEnters, "spell-enters-battlefield"),
    (M::AttackNoManaWindow, "attack-mana-window-skipped"),
    (M::AttackCostUnpaid, "attack-cost-unpaid"),
    (M::BlockNoManaWindow, "block-mana-window-skipped"),
    (M::BlockCostUnpaid, "block-cost-unpaid"),
    (M::BlockPaidRolledBack, "block-paid-rolled-back"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SpellCardEnters,
        &["400.4a"],
        &[
            "an-instant-cannot-enter-the-battlefield",
            "a-sorcery-cannot-enter-the-battlefield",
            "an-instant-or-sorcery-card-from-any-zone-cannot-enter-the-battlefield",
        ],
    ),
    (M::CommandSameZoneKeeps, &["400.10"], &["a-card-moved-to-its-own-zone-is-a-new-object"]),
    (M::HandUnknownToHolder, &["402.3"], &["a-zone-is-public-or-hidden"]),
    (
        M::AttackNoManaWindow,
        &["508.1i"],
        &["attack-cost-requires-mana-to-attack", "mana-barred-from-nonartifact-spells-pays-an-attack-tax"],
    ),
    (
        M::AttackCostUnpaid,
        &["508.1j"],
        &["attack-cost-requires-mana-to-attack", "unpayable-attack-cost-rolls-back-the-declaration"],
    ),
    (
        M::BlockNoManaWindow,
        &["509.1e"],
        &["block-cost-requires-mana-to-block"],
    ),
    (
        M::BlockCostUnpaid,
        &["509.1f"],
        &["block-cost-does-not-force-payment-for-requirement"],
    ),
    (M::BlockPaidRolledBack, &["509.1f"], &["block-cost-requires-mana-to-block"]),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::SpellCardEnters, "gx-core::act::entering"),
    (M::CommandSameZoneKeeps, "gx-state::zone"),
    (M::HandUnknownToHolder, "gx-view::seat_view"),
    (M::AttackNoManaWindow, "gx-core::control::combat::pay"),
    (M::AttackCostUnpaid, "gx-core::control::combat::pay"),
    (M::BlockNoManaWindow, "gx-core::control::combat::pay"),
    (M::BlockCostUnpaid, "gx-core::control::combat::pay"),
    (M::BlockPaidRolledBack, "gx-core::control::combat::pay"),
];

/// The `after` hook reads the slots as they were.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl super::hooks::Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        let n = g.n();
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            match self {
                M::CommandSameZoneKeeps
                    if now.zone == old.zone
                        && now.incarnation != old.incarnation
                        && zone::kind(now.zone, n) == ZoneKind::Command =>
                {
                    g.write_slot(i, |s| s.incarnation = old.incarnation);
                }
                M::HandUnknownToHolder if zone::kind(now.zone, n) == ZoneKind::Hand => {
                    g.write_slot(i, |s| s.known = 0);
                }
                _ => {}
            }
        }
        Ok(())
    }
}
