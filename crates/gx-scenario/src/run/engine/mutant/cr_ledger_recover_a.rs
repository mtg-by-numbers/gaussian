// group: LedgerRecoverA + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_ledger_recover_a`: a wrong engine of
//! its own for ids whose only proof was a copy, or was credited to a neighbour
//! (#4806; one id per kill, #3507). Each variant turns on one
//! `gx_state::mutant` point that breaks the one thing its id says. Compiled in
//! a debug build only.

group! {
    LedgerRecoverA;
    /// A mana ability resolved over a spell hands priority to the next seat.
    ManaAbilityPassesOverStack,
    /// Only a card from a hand is stopped from entering as an instant or sorcery.
    SpellEntryHandOnly,
    /// A payment takes the whole cell of the pool it draws from.
    PayTakesWholeCell,
    /// The generic part of a cost need not be covered.
    GenericCostUnpaid,
    /// A reselected attacker is taken out of combat.
    ReselectRemovesAttacker,
    /// A spell removed without resolving goes to exile.
    RemovedSpellExiled,
    /// A card put in face down meets the entry of its hidden front face.
    FaceDownKeepsFrontEntry,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ManaAbilityPassesOverStack, "mana-ability-passes-over-stack"),
    (M::SpellEntryHandOnly, "spell-entry-hand-only"),
    (M::PayTakesWholeCell, "pay-takes-whole-cell"),
    (M::GenericCostUnpaid, "generic-cost-unpaid"),
    (M::ReselectRemovesAttacker, "reselect-removes-attacker"),
    (M::RemovedSpellExiled, "removed-spell-exiled"),
    (M::FaceDownKeepsFrontEntry, "face-down-keeps-front-entry"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the CR ids and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ManaAbilityPassesOverStack,
        &["405.6c"],
        &["a-mana-ability-resolves-over-a-spell-on-the-stack"],
    ),
    (
        M::SpellEntryHandOnly,
        &["400.4a"],
        &["an-instant-or-sorcery-card-from-any-zone-cannot-enter-the-battlefield"],
    ),
    (
        M::PayTakesWholeCell,
        &["118.3a"],
        &["paying-mana-takes-its-cost-from-the-pool"],
    ),
    (
        M::GenericCostUnpaid,
        &["118.3"],
        &["a-cost-needs-its-resources"],
    ),
    (
        M::ReselectRemovesAttacker,
        &["508.7"],
        &["a-reselected-attacker-attacks-the-new-defender-but-did-not-attack-again"],
    ),
    (
        M::RemovedSpellExiled,
        &["608.3b"],
        &["an-aura-with-an-illegal-target-goes-to-the-graveyard"],
    ),
    (
        M::FaceDownKeepsFrontEntry,
        &["708.3"],
        &["a-manifested-card-ignores-its-front-face-entry"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ManaAbilityPassesOverStack, "gx-core::control::activate"),
    (M::SpellEntryHandOnly, "gx-core::act::entering"),
    (M::PayTakesWholeCell, "gx-core::mana"),
    (M::GenericCostUnpaid, "gx-core::mana"),
    (M::ReselectRemovesAttacker, "gx-state::event"),
    (M::RemovedSpellExiled, "gx-core::control::resolve"),
    (M::FaceDownKeepsFrontEntry, "gx-core::act::entering"),
];
