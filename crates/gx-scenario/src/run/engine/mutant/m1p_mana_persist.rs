// group: M1pManaPersist + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_persist`: the wrong engines of mana that does not
//! empty as steps end (CR 106.4, 500.5, 514.2, 601.2h), each a branch behind
//! `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaPersist;
    /// A persisting unit empties at a step end like any other mana (wrong, CR 106.4, 611.2a). Point
    /// `mana-persist-ignored` in `gx-core::control::step::pool`.
    EmptiesPersisted,
    /// A persisting unit survives the cleanup step's 514.2 as it is, into the next turn (wrong,
    /// CR 514.2, 500.5). Point `mana-persist-past-cleanup` in `gx-core::control::step::pool`.
    KeepsPersistedPastCleanup,
    /// The payer spends a persisting unit before a plain unit of the same type (wrong, CR 601.2h).
    /// Point `mana-persist-spent-first` in `gx-core::mana`.
    SpendsPersistedFirst,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EmptiesPersisted, "mana-persist-ignored"),
    (M::KeepsPersistedPastCleanup, "mana-persist-past-cleanup"),
    (M::SpendsPersistedFirst, "mana-persist-spent-first"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EmptiesPersisted,
        &["106.4", "500.5"],
        &["a-real-attack-trigger-mana-stays-until-the-cleanup-step"],
    ),
    (
        M::KeepsPersistedPastCleanup,
        &["500.5"],
        &["a-real-attack-trigger-mana-stays-until-the-cleanup-step"],
    ),
    (
        M::SpendsPersistedFirst,
        &["601.2h"],
        &["a-real-plain-mana-pays-before-mana-that-stays"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmptiesPersisted, "gx-core::control::step::pool"),
    (M::KeepsPersistedPastCleanup, "gx-core::control::step::pool"),
    (M::SpendsPersistedFirst, "gx-core::mana"),
];
