// group: EngManaSpentLost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mana_spent_lost`: the engine points for a cost one part of
//! which can no longer be paid once its mana is made (CR 118.3, 601.2h, 602.2b). Compiled in a debug
//! build only.

group! {
    EngManaSpentLost;
    /// Who activates an ability is asked which mana is spent, though the life its cost needs is gone
    /// (wrong, CR 118.3, 602.2b).
    AskedForALostActivation,
    /// Who casts a spell is asked which mana is spent, though the life its cost needs is gone (wrong,
    /// CR 118.3, 601.2h).
    AskedForALostCast,
    /// What was tested as the activation began is tested again once the mana is made, and the payer
    /// is not asked which mana is spent when it no longer holds (wrong, CR 602.5b, 118.3a).
    ConditionTestedAgain,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AskedForALostActivation, "lost-activation-asks-which-mana"),
    (M::AskedForALostCast, "lost-cast-asks-which-mana"),
    (M::ConditionTestedAgain, "activation-condition-tested-again"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AskedForALostActivation,
        &["602.2b", "118.3"],
        &["an-activation-whose-life-the-mana-took-is-taken-back-at-once"],
    ),
    (
        M::AskedForALostCast,
        &["601.2h", "118.3"],
        &["a-cast-whose-life-the-mana-took-is-taken-back-at-once"],
    ),
    (
        M::ConditionTestedAgain,
        &["602.2b", "118.3a"],
        &["a-condition-the-mana-ended-still-lets-the-payer-say-which-mana-is-spent"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AskedForALostActivation, "gx-core::control::activate::pay"),
    (M::AskedForALostCast, "gx-core::control::cast::costs"),
    (M::ConditionTestedAgain, "gx-core::control::activate::pay"),
];
