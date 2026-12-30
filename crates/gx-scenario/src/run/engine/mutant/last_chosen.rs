// group: LastChosen + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::last_chosen`: wrong engines of a choice a permanent keeps as its
//! ability resolves, the last one in place of the one before (CR 607.2d).

group! {
    LastChosen;
    /// The first choice stands, whatever is chosen later (wrong, CR 607.2d).
    FirstStands,
    /// A creature that attacks any player counts as attacking the chosen one (wrong, CR 508.1b).
    AnyPlayerIsChosen,
    /// What a static ability does is not worked out again after the choice (wrong, CR 611.3a).
    StaticsSleep,
    /// What a permanent chose under one copy effect counts under the next one (wrong, CR 607.5).
    OtherCopyCounts,
    /// What a permanent chose under a copy effect takes the place of its own choice (wrong, CR 607.5).
    CopyChoiceIsOwn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FirstStands, "kept-choice-first-stands"),
    (M::AnyPlayerIsChosen, "attacked-chosen-player-is-any"),
    (M::StaticsSleep, "kept-choice-not-rewalked"),
    (M::OtherCopyCounts, "given-choice-of-another-copy"),
    (M::CopyChoiceIsOwn, "given-choice-is-its-own"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstStands,
        &["607.2d"],
        &[
            "a-real-enchantment-sends-attacks-in-the-direction-it-chose-last",
            "a-real-creature-gives-menace-to-what-attacks-the-player-it-chose-last",
            "a-real-creature-strengthens-what-attacks-the-player-it-chose-last",
        ],
    ),
    (
        M::AnyPlayerIsChosen,
        &["607.2d"],
        &[
            "a-real-creature-gives-menace-to-what-attacks-the-player-it-chose-last",
            "a-real-creature-strengthens-what-attacks-the-player-it-chose-last",
        ],
    ),
    (
        M::StaticsSleep,
        &["607.2d"],
        &["a-real-land-seals-the-lands-with-the-name-it-chose"],
    ),
    (
        M::OtherCopyCounts,
        &["607.5"],
        &[
            "a-real-mirror-that-is-a-copy-again-has-chosen-nobody-yet",
            "a-real-mirror-copied-over-before-its-choice-keeps-it-for-no-ability",
        ],
    ),
    (
        M::CopyChoiceIsOwn,
        &["607.5"],
        &["a-real-creature-has-its-own-choice-again-once-it-is-no-copy"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstStands, "gx-core::exec::linked"),
    (M::AnyPlayerIsChosen, "gx-view::chars::attacked"),
    (M::StaticsSleep, "gx-view::derive::dynamic"),
    (M::OtherCopyCounts, "gx-view::chars::chosen"),
    (M::CopyChoiceIsOwn, "gx-core::exec::linked"),
];
