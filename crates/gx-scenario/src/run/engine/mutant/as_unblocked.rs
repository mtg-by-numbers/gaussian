// group: AsUnblocked + HOMES + SCOPED + POINTS
//! Engine points: "assign its combat damage as though it weren't blocked" (CR 510.1c, 609.4),
//! each a one-line wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    AsUnblocked;
    /// The creature's controller is not asked: the damage always passes the blockers (CR 609.4).
    Forced,
    /// What the creature would have assigned to its blocker still counts there for a trampler
    /// (CR 702.19b).
    BlockerShare,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::Forced, "as-unblocked-is-forced"),
    (M::BlockerShare, "as-unblocked-blocker-share"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::Forced,
        &["609.4"],
        &[
            "a-real-blocked-creature-may-still-assign-its-damage-to-its-blocker",
            "a-real-creature-that-declines-divides-its-damage-among-its-blockers",
        ],
    ),
    (
        M::BlockerShare,
        &["702.19b"],
        &["a-real-creature-passing-its-blocker-gives-a-trampler-beside-it-no-help"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::Forced, "gx-core::control::combat::assign"),
    (M::BlockerShare, "gx-core::control::combat::assign"),
];
