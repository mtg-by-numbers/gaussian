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
    CrimePerTarget,
    /// A card in an opponent's graveyard is not weighed (CR 700.13, 404.1).
    CrimeIgnoresGraveyard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CrimeNeverEmitted, "crime-never-emitted"),
    (M::CrimePerTarget, "crime-per-target"),
    (M::CrimeIgnoresGraveyard, "crime-ignores-graveyard"),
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
        M::CrimePerTarget,
        &["700.13"],
        &["a-spell-or-ability-that-targets-an-opponent-side-is-a-crime"],
    ),
    (
        M::CrimeIgnoresGraveyard,
        &["700.13"],
        &["a-spell-or-ability-that-targets-an-opponent-side-is-a-crime"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CrimeNeverEmitted, "gx-core::trigger::becomes_target"),
    (M::CrimePerTarget, "gx-core::trigger::becomes_target"),
    (M::CrimeIgnoresGraveyard, "gx-core::trigger::becomes_target"),
];
