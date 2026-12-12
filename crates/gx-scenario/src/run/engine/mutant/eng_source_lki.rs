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
    /// `gx_core::replace::source::departed_chars` reads no held entry, so a
    /// source that has left the battlefield is tested as the card it is now,
    /// not as a creature its controller controlled (CR 608.2h, 609.7, 614.1a).
    LeftSourceHasNoZone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SourceLkiIgnored, "source-lki-ignored"),
    (M::LeftSourceHasNoZone, "left-source-has-no-zone"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourceLkiIgnored,
        &["113.7a", "608.2h", "615.1"],
        &["a-sacrificed-creature-source-is-still-prevented-as-a-creature"],
    ),
    (
        M::LeftSourceHasNoZone,
        &["608.2h", "609.7", "614.1a"],
        &["a-sacrificed-creature-source-is-still-doubled-as-a-creature-you-control"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SourceLkiIgnored, "gx-core::replace::source")];
