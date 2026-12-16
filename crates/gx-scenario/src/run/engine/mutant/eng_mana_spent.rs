// group: EngManaSpent + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_mana_spent`: the engine point for
//! reading mana spent to cast a spell (CR 601.2h). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngManaSpent;
    /// `gx_core::mana::spent::read` always returns 0, so a spell or entering
    /// permanent sees no mana spent to cast it (CR 601.2h).
    ManaSpentReadsZero,
    /// The ordering pass ranks a cast spell's mana record rows by the active
    /// seat and not with the move that makes their object, so a spell its
    /// non-active controller cast enters after its own record (CR 101.4, 400.7).
    ManaRecordRankedAlone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ManaSpentReadsZero, "mana-spent-reads-zero"),
    (M::ManaRecordRankedAlone, "mana-record-ranked-alone"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ManaSpentReadsZero,
        &["601.2h"],
        &["a-real-spell-reads-the-mana-spent-to-cast-it"],
    ),
    (
        M::ManaSpentReadsZero,
        &["608.2h"],
        &[
            "a-real-enters-trigger-targets-by-the-mana-spent-to-cast-it",
            "a-real-enters-trigger-targets-by-the-colours-of-mana-spent",
        ],
    ),
    (
        M::ManaRecordRankedAlone,
        &["400.7"],
        &["a-spell-cast-at-instant-speed-keeps-its-mana-record-as-it-enters"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ManaSpentReadsZero, "gx-core::mana::spent"),
    (M::ManaRecordRankedAlone, "gx-core::replace::apnap"),
];
