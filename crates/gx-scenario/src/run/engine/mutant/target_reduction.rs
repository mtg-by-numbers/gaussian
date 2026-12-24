// group: TargetReduction + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::target_reduction`: wrong engines for a cost that a target
//! still to be chosen makes less (CR 601.2b, 601.2c, 601.2f; #7217). Each engine point is
//! a cold `gx_state::mutant::on` point in `gx-core`. Debug builds only.

group! {
    TargetReduction;
    /// X and a symbol's payment are announced as if no target took anything off (wrong, CR 601.2b).
    TargetReductionNotAnnounced,
    /// X is announced as if a target took its part off at every X (wrong, CR 601.2c).
    ReductionAtAnyX,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::TargetReductionNotAnnounced,
        "target-reduction-not-announced",
    ),
    (M::ReductionAtAnyX, "target-reduction-at-any-x"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetReductionNotAnnounced,
        &["601.2f"],
        &[
            "a-real-x-is-announced-as-high-as-the-reduction-for-a-target-allows",
            "a-real-x-is-announced-as-high-as-the-spells-own-reduction-for-a-target-allows",
        ],
    ),
    (
        M::ReductionAtAnyX,
        &["601.2f"],
        &["a-real-x-for-which-no-target-gets-the-reduction-is-not-offered"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::TargetReductionNotAnnounced,
        "gx-core::control::cast::costmods",
    ),
    (M::ReductionAtAnyX, "gx-core::control::cast::costmods"),
];
