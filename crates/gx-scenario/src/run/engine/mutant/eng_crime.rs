// group: EngCrime + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_crime`: the engine points for
//! committing a crime (CR 700.13). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngCrime;
    /// A spell or ability that targets an opponent or an opponent's things
    /// commits no crime (CR 700.13).
    CrimeNeverEmitted,
    /// Each qualifying target is a crime of its own, not one for the spell or
    /// ability (CR 700.13).
    EachTargetACrime,
    /// A card in an opponent's graveyard is not weighed (CR 700.13, 404.1).
    CrimeIgnoresGraveyard,
    /// A crime is counted only when some card has a crime trigger, so a card
    /// that only asks whether one was committed this turn finds none
    /// (CR 700.13, 500.4).
    CrimeCountedOnlyWithATrigger,
    /// New targets chosen for a copy, or for a spell or ability already on the
    /// stack, commit a crime as a cast's do (CR 700.13, 707.10).
    NewTargetsACrime,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CrimeNeverEmitted, "crime-never-emitted"),
    (M::EachTargetACrime, "crime-per-target"),
    (M::CrimeIgnoresGraveyard, "crime-ignores-graveyard"),
    (
        M::CrimeCountedOnlyWithATrigger,
        "crime-counted-only-with-a-trigger",
    ),
    (M::NewTargetsACrime, "new-targets-a-crime"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CrimeNeverEmitted,
        &["700.13"],
        &["a-spell-or-ability-that-targets-an-opponent-side-is-a-crime"],
    ),
    (
        M::EachTargetACrime,
        &["700.13"],
        &["a-spell-or-ability-that-targets-an-opponent-side-is-a-crime"],
    ),
    (
        M::CrimeIgnoresGraveyard,
        &["700.13"],
        &["a-spell-or-ability-that-targets-an-opponent-side-is-a-crime"],
    ),
    (
        M::CrimeCountedOnlyWithATrigger,
        &["700.13"],
        &["a-real-crime-reader-is-counted-without-any-crime-trigger"],
    ),
    (
        M::NewTargetsACrime,
        &["700.13"],
        &[
            "a-copy-of-a-spell-that-targets-an-opponent-is-no-crime",
            "a-spell-given-an-opponent-as-its-new-target-is-no-crime",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CrimeNeverEmitted, "gx-core::trigger::becomes_target"),
    (M::EachTargetACrime, "gx-core::trigger::becomes_target"),
    (M::CrimeIgnoresGraveyard, "gx-core::trigger::becomes_target"),
    (
        M::CrimeCountedOnlyWithATrigger,
        "gx-scenario::run::engine::program",
    ),
    (M::NewTargetsACrime, "gx-core::control::cast::resolving"),
];
