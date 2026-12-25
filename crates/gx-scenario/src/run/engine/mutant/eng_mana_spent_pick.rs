// group: EngManaSpentPick + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mana_spent_pick`: the engine points for the question which
//! mana of the pool pays a cost (CR 118.3a, 601.2h, 602.2b; #6767, #6945). Compiled in a debug
//! build only.

group! {
    EngManaSpentPick;
    /// The engine takes its own pick where two leave different mana (wrong, CR 118.3a).
    ManaSpentNotAsked,
    /// A pick after which the payment around it cannot be finished is listed too (wrong,
    /// CR 601.2g, 601.2h).
    ManaSpentListsDeadWays,
    /// The engine takes its own pick where the cost of an attack is paid (wrong, CR 118.3a, 508.1j).
    AttackManaNotAsked,
    /// The engine takes its own pick where the cost of a block is paid (wrong, CR 118.3a, 509.1f).
    BlockManaNotAsked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ManaSpentNotAsked, "mana-spent-not-asked"),
    (M::ManaSpentListsDeadWays, "mana-spent-lists-dead-ways"),
    (M::AttackManaNotAsked, "attack-mana-not-asked"),
    (M::BlockManaNotAsked, "block-mana-not-asked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ManaSpentNotAsked,
        &["118.3a", "601.2h"],
        &["the-payer-says-which-mana-pays-a-spell-s-generic-cost"],
    ),
    (
        M::ManaSpentListsDeadWays,
        &["601.2g"],
        &["a-pick-that-ends-the-payment-is-not-listed"],
    ),
    (
        M::AttackManaNotAsked,
        &["508.1j"],
        &["the-attacking-player-says-which-mana-pays-an-attack-tax"],
    ),
    (
        M::BlockManaNotAsked,
        &["509.1f"],
        &["the-defending-player-says-which-mana-pays-a-block-tax"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ManaSpentNotAsked, "gx-core::control::spend"),
    (M::ManaSpentListsDeadWays, "gx-core::control::spend"),
    (M::AttackManaNotAsked, "gx-core::control::combat::pay"),
    (M::BlockManaNotAsked, "gx-core::control::combat::pay"),
];
