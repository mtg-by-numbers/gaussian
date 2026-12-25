// group: Cr45Ledger + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_4_5_ledger`: a wrong engine of its own
//! for each of the ids of sections 4 and 5 whose only kill belonged to a neighbour id
//! (#4806). Each row names exactly one id. Store breaks run in the `after` hook;
//! engine points sit in `gx-core` behind `gx_state::mutant::on("name")`
//! (debug builds only).

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, ZoneKind};

group! {
    Cr45Ledger;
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
    /// A creature that blocks two attackers pays its cost to block for each of
    /// them (CR 509.1d).
    BlockCostPerAttacker,
    /// Whether a block's cost can be paid is told by how much mana there could
    /// be alone, not by which abilities can be used together (CR 509.1e, 605.3a).
    BlockCostJudgeUnread,
    /// A block is not offered when only what is tapped for its cost turns on the source that pays the
    /// rest (CR 509.1e, 602.5b, 605.3a).
    BlockCostOwnTapsUnread,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackNoManaWindow, "attack-mana-window-skipped"),
    (M::AttackCostUnpaid, "attack-cost-unpaid"),
    (M::BlockNoManaWindow, "block-mana-window-skipped"),
    (M::BlockCostUnpaid, "block-cost-unpaid"),
    (M::BlockPaidRolledBack, "block-paid-rolled-back"),
    (M::BlockCostPerAttacker, "block-cost-per-attacker"),
    (M::BlockCostJudgeUnread, "block-cost-judge-unread"),
    (M::BlockCostOwnTapsUnread, "block-cost-own-taps-unread"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
    (
        M::BlockCostPerAttacker,
        &["509.1d"],
        &[
            "a-creature-that-blocks-two-attackers-pays-its-cost-to-block-once",
            "a-cost-to-block-one-player-s-creatures-is-paid-once-for-each-blocker",
        ],
    ),
    (
        M::BlockCostJudgeUnread,
        &["509.1e"],
        &["a-block-is-offered-when-the-blocker-itself-is-tapped-for-the-cost"],
    ),
    (
        M::BlockCostOwnTapsUnread,
        &["611.3a"],
        &["a-block-is-offered-when-only-a-land-tapped-for-it-turns-a-source-on"],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::HandUnknownToHolder, "gx-view::seat_view"),
    (M::AttackNoManaWindow, "gx-core::control::combat::pay"),
    (M::AttackCostUnpaid, "gx-core::control::combat::pay"),
    (M::BlockNoManaWindow, "gx-core::control::combat::pay"),
    (M::BlockCostUnpaid, "gx-core::control::combat::pay"),
    (M::BlockPaidRolledBack, "gx-core::control::combat::pay"),
    (M::BlockCostPerAttacker, "gx-core::control::combat::checks"),
    (M::BlockCostJudgeUnread, "gx-core::control::combat::afford"),
    (M::BlockCostOwnTapsUnread, "gx-core::control::combat::afford"),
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
        for i in 0..b.slots.len() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            match self {
                M::HandUnknownToHolder if zone::kind(now.zone, n) == ZoneKind::Hand => {
                    g.write_slot(i, |s| s.known = 0);
                }
                _ => {}
            }
        }
        Ok(())
    }
}
