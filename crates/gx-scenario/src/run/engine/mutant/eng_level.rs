// group: EngLevel + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_level`: engine points for leveler
//! cards and level up (CR 702.87, 711; `docs/rules/709-711-split-flip-leveler.md`).
//! A variant is a one-line wrong branch in the engine behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngLevel;
    /// A leveler's level counters read one high, so the first band starts a
    /// level early (CR 711.5).
    LevelCountersReadOneHigh,
    /// A leveler's level counters read three at most, so a band with an upper
    /// end is never left (CR 711.2a).
    LevelCountersStopAtThree,
    /// A leveler's level counters read zero past five, so a band with no upper
    /// end stops applying (CR 711.2b).
    LevelCountersWrapPastFive,
    /// A sorcery-speed ability, level up among them, is offered while
    /// something is on the stack (CR 702.87a).
    SorceryAbilityIgnoresTheStack,
    /// A Class's level bar also puts a level counter on the Class (CR 711.7).
    ClassBarAddsLevelCounter,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LevelCountersReadOneHigh, "level-counters-read-one-high"),
    (M::LevelCountersStopAtThree, "level-counters-stop-at-three"),
    (M::LevelCountersWrapPastFive, "level-counters-wrap-past-five"),
    (
        M::SorceryAbilityIgnoresTheStack,
        "sorcery-ability-ignores-the-stack",
    ),
    (M::ClassBarAddsLevelCounter, "class-bar-adds-level-counter"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LevelCountersReadOneHigh,
        &["711.5"],
        &["a-leveler-band-applies-only-within-its-level-counter-range"],
    ),
    (
        M::LevelCountersStopAtThree,
        &["711.2a"],
        &["a-leveler-band-applies-only-within-its-level-counter-range"],
    ),
    (
        M::LevelCountersWrapPastFive,
        &["711.2b"],
        &["a-leveler-band-applies-only-within-its-level-counter-range"],
    ),
    (
        M::SorceryAbilityIgnoresTheStack,
        &["702.87a"],
        &["level-up-puts-a-level-counter-at-sorcery-speed"],
    ),
    (
        M::SorceryAbilityIgnoresTheStack,
        &["702.87"],
        &["level-up-puts-a-level-counter-at-sorcery-speed"],
    ),
    (
        M::ClassBarAddsLevelCounter,
        &["711.7"],
        &["a-class-level-bar-puts-no-level-counter-on-the-class"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LevelCountersReadOneHigh, "gx-view::sba_cand"),
    (M::LevelCountersStopAtThree, "gx-view::sba_cand"),
    (M::LevelCountersWrapPastFive, "gx-view::sba_cand"),
    (
        M::SorceryAbilityIgnoresTheStack,
        "gx-core::control::activate",
    ),
    (M::ClassBarAddsLevelCounter, "gx-core::control::resolve"),
];
