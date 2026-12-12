//! `gx-scenario::run::engine::mutant::eng_mana`: engine points for mana added
//! from a computed amount (CR 106.4, 605.3b). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngMana;
    /// An `ADD_MANA` whose word names several units adds one (CR 106.4).
    CountedManaAddsOne,
    /// An `ADD_MANA` whose word names no unit still adds one (CR 106.4).
    CountedManaAddsAtLeastOne,
    /// Mana from a snow permanent is never tagged with `unit::SNOW` (CR 107.4h, 205.4g).
    SnowManaUntagged,
    /// A mana ability that stopped for an option goes on without the answer (CR 605.3b).
    ManaAbilityAnswerDropped,
    /// A "tapped for mana" trigger hears only the mana added after the last stop (CR 106.12a).
    ManaTriggerLastStageOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CountedManaAddsOne, "counted-mana-adds-one"),
    (M::CountedManaAddsAtLeastOne, "counted-mana-adds-at-least-one"),
    (M::SnowManaUntagged, "snow-mana-untagged"),
    (M::ManaAbilityAnswerDropped, "mana-ability-answer-dropped"),
    (M::ManaTriggerLastStageOnly, "mana-trigger-last-stage-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountedManaAddsOne,
        &["605.3b"],
        &["mana-added-for-each-object-follows-the-count"],
    ),
    (
        M::CountedManaAddsAtLeastOne,
        &["605.3b"],
        &["mana-added-for-each-object-follows-the-count"],
    ),
    (
        M::SnowManaUntagged,
        &["107.4h", "205.4g"],
        &["mana-from-a-snow-permanent-pays-snow-costs"],
    ),
    (
        M::ManaAbilityAnswerDropped,
        &["605.3b"],
        &["two-mana-in-any-combination-adds-the-colours-chosen"],
    ),
    (
        M::ManaTriggerLastStageOnly,
        &["106.12a"],
        &["two-mana-in-any-combination-is-heard-by-a-tap-trigger"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountedManaAddsOne, "gx-core::exec::seat_ops"),
    (M::CountedManaAddsAtLeastOne, "gx-core::exec::seat_ops"),
    (M::SnowManaUntagged, "gx-core::mana"),
    (M::ManaAbilityAnswerDropped, "gx-core::control::activate"),
    (M::ManaTriggerLastStageOnly, "gx-core::control::activate"),
];
