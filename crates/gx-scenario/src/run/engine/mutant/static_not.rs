// group: StaticNot + HOMES + SCOPED + POINTS
//! Engine point: the negation of a static's gate (CR 611.3a, 508.1c, 509.1b).
//! A variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    StaticNot;
    /// A negated gate reads as the gate itself: "can't attack unless you
    /// control another artifact" restricts the creature while the artifact
    /// is there, and frees it while it is not (CR 611.3a, 508.1c).
    StaticNotIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::StaticNotIgnored, "static-not-ignored")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::StaticNotIgnored,
    &["611.3a", "508.1c"],
    &[
        "a-restriction-under-a-count-follows-the-board-between-two-combats",
        "a-negated-count-reads-only-its-controllers-board",
        "an-empty-hand-gate-reads-only-its-controllers-hand",
        "a-low-life-gate-reads-only-its-controllers-life",
        "a-static-on-turns-other-than-yours-skips-your-own-turn",
        "a-static-on-turns-other-than-yours-follows-its-controller",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::StaticNotIgnored, "gx-view::chars::scope")];
