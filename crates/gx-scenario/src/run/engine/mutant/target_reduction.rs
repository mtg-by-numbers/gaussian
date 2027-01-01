// group: TargetReduction + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::target_reduction`: wrong engines for a cost that a target
//! still to be chosen makes less (CR 601.2b, 601.2c, 601.2f, 601.2h; #7217). Each engine point is
//! a cold `gx_state::mutant::on` point in `gx-core`. Debug builds only.

group! {
    TargetReduction;
    /// A spell that can be paid for only with what a permanent takes off for its target is not
    /// listed (wrong, CR 601.2f).
    ReducedSpellNotListed,
    /// X and a symbol's payment are announced as if no target took anything off (wrong, CR 601.2b).
    TargetReductionNotAnnounced,
    /// X is announced as if a target took its part off at every X (wrong, CR 601.2c).
    ReductionAtAnyX,
    /// A kicker is asked as if the target it adds took nothing off (wrong, CR 702.33g).
    KickedReductionUnread,
    /// A target, or no target, that leaves the total more than can be paid is offered (wrong, CR
    /// 601.2h).
    UnpaidTargetOffered,
    /// A search cut short counts a reduction for targets that can't get it (wrong, CR 601.2f).
    ReductionByAnyPlace,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReducedSpellNotListed, "target-reduction-not-listed"),
    (
        M::TargetReductionNotAnnounced,
        "target-reduction-not-announced",
    ),
    (M::ReductionAtAnyX, "target-reduction-at-any-x"),
    (M::KickedReductionUnread, "kicked-target-reduction-unread"),
    (
        M::UnpaidTargetOffered,
        "target-reduction-choice-unread",
    ),
    (M::ReductionByAnyPlace, "target-reduction-by-any-place"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReducedSpellNotListed,
        &["601.2f"],
        &["a-real-spell-is-castable-when-the-reduction-for-its-target-makes-it-payable"],
    ),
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
    (
        M::KickedReductionUnread,
        &["601.2f"],
        &["a-real-kicker-that-adds-the-target-with-the-reduction-is-offered"],
    ),
    (
        M::UnpaidTargetOffered,
        &["601.2f"],
        &[
            "a-real-spell-that-only-a-creature-target-makes-payable-is-offered-no-player",
            "a-real-spell-with-up-to-two-targets-must-take-the-one-that-makes-it-payable",
            "a-real-x-that-only-a-creature-target-makes-payable-is-offered-no-player",
            "a-reduction-for-a-target-reads-one-of-up-to-two",
        ],
    ),
    (
        M::ReductionByAnyPlace,
        &["601.2f"],
        &["a-real-spell-none-of-whose-many-targets-gets-the-reduction-is-not-castable"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ReducedSpellNotListed,
        "gx-core::control::cast::costmods",
    ),
    (
        M::TargetReductionNotAnnounced,
        "gx-core::control::cast::costmods",
    ),
    (M::ReductionAtAnyX, "gx-core::control::cast::costmods"),
    (M::KickedReductionUnread, "gx-core::control::cast::costmods"),
    (
        M::UnpaidTargetOffered,
        "gx-core::control::cast::costmods",
    ),
    (M::ReductionByAnyPlace, "gx-core::control::cast::costmods"),
];
