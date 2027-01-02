// group: EngSourceLki + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_source_lki`: the engine point for
//! reading last-known information of a departed damage source in damage
//! prevention source filters (CR 113.7a, 608.2h, 615.1). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngSourceLki;
    /// `gx_core::replace::source::source_chars` returns `None` when the damage
    /// source has left its zone, so a creature-keyed prevention fails to
    /// prevent damage from a sacrificed creature's ability (CR 113.7a, 608.2h,
    /// 615.1).
    SourceLkiIgnored,
    /// A damage source that has left is asked by a replacement for its counters and for whether it
    /// entered this turn as if it had none and had not (wrong, CR 608.2h).
    LeftSourceStateLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SourceLkiIgnored, "source-lki-ignored"),
    (M::LeftSourceStateLost, "left-source-state-lost"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourceLkiIgnored,
        &["113.7a", "608.2h", "615.1"],
        &[
            "a-sacrificed-creature-source-is-still-prevented-as-a-creature",
            "a-sacrificed-creature-source-is-still-doubled-as-a-creature-you-control",
            "a-stolen-creature-sacrificed-as-a-cost-is-still-doubled-for-who-controlled-it",
            "a-real-artifact-prevents-what-an-attacker-without-flying-that-left-deals",
            "a-real-instant-prevents-what-an-attacker-that-left-deals",
            "another-real-instant-prevents-what-an-attacker-that-left-deals",
        ],
    ),
    (
        M::LeftSourceStateLost,
        &["608.2h"],
        &[
            "a-real-doubler-asks-a-sacrificed-creature-whether-it-entered-this-turn",
            "a-real-doubler-asks-a-source-that-left-for-the-counters-it-had",
            "a-real-doubler-asks-a-source-that-left-for-its-plus-one-counter",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SourceLkiIgnored, "gx-core::replace::source"),
    (M::LeftSourceStateLost, "gx-core::replace::program_filter"),
];
