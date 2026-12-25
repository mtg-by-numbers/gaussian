// group: EngDefendingFallback + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_defending_fallback`: the engine point
//! for the defending-player fallback of a trigger whose attacker left combat
//! (CR 508.5, 509.3e). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngDefendingFallback;
    /// The defending-player fallback omits the `On::Attacks` check and reads
    /// another trigger's event amount (such as a blocker count) as a defending
    /// seat minus 1 (CR 508.5, 509.3e).
    DefendingFallbackIgnoresOnAttacks,
    /// A blocked trigger that an effect staged (a change row) saves no
    /// defending seat (CR 508.5, 509.3c, 603.7c).
    BecomeBlockedSavesNoDefender,
    /// An attacking creature's activated ability saves no defending seat, so
    /// it reads none once its source left combat (CR 508.5).
    ActivationSavesNoDefender,
    /// The trigger of an attacker no creature blocked keeps no defending seat, so it
    /// reads none once its source left combat (CR 508.5, 509.3g).
    UnblockedKeepsNoDefender,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::DefendingFallbackIgnoresOnAttacks,
        "defending-fallback-ignores-on-attacks",
    ),
    (
        M::BecomeBlockedSavesNoDefender,
        "become-blocked-saves-no-defender",
    ),
    (
        M::ActivationSavesNoDefender,
        "activation-saves-no-defender",
    ),
    (M::UnblockedKeepsNoDefender, "unblocked-keeps-no-defender"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DefendingFallbackIgnoresOnAttacks,
        &["508.5", "509.3e"],
        &["a-blocker-count-trigger-does-not-read-its-count-as-a-defending-player"],
    ),
    (
        M::BecomeBlockedSavesNoDefender,
        &["702.130a"],
        &["afflict-costs-the-life-once-an-effect-made-it-blocked-and-its-source-is-gone"],
    ),
    (
        M::ActivationSavesNoDefender,
        &["508.5", "508.5a"],
        &["a-removed-attackers-ability-target-stays-on-its-defending-player"],
    ),
    (
        M::UnblockedKeepsNoDefender,
        &["508.5"],
        &["a-real-unblocked-attacker-that-was-sacrificed-still-names-its-defending-player"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::DefendingFallbackIgnoresOnAttacks,
        "gx-core::control::combat::defended",
    ),
    (M::BecomeBlockedSavesNoDefender, "gx-core::trigger"),
    (
        M::ActivationSavesNoDefender,
        "gx-core::control::activate::stages",
    ),
    (
        M::UnblockedKeepsNoDefender,
        "gx-core::control::combat::defended",
    ),
];
