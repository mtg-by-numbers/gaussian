// group: TargetCount + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::target_count`: the wrong engines of a
//! target word whose number the announced X bounds (CR 601.2c, 107.3a;
//! `gx_core::control::cast::count`).

group! {
    TargetCount;
    /// An "X target" word is not capped at X (CR 601.2c).
    TargetCountIgnoresMax,
    /// An "X target" word may end below X: `DONE` is offered early (CR 601.2c).
    TargetCountDoneEarly,
    /// An "X target" word with one target gone at resolution does nothing:
    /// the rest of the word is not acted on (CR 608.2b).
    XWordAnyGoneFizzles,
    /// An "up to X" word left unchosen does nothing: the spell is removed as
    /// if its targets were all illegal (CR 601.2c, 608.2b).
    UpToXNoneFizzles,
    /// The "X target" word of a mode not chosen still holds X to its legal
    /// targets: X is offered only up to them (CR 700.2c, 601.2c).
    TargetCountWindowIgnoresMode,
    /// A pick of an "X target" run word that became an illegal target is acted on
    /// at resolution (CR 608.2b).
    XRunPicksNotRechecked,
    /// A spell with one more target than the times it was kicked is offered as many kicks as its player
    /// can pay for, whatever targets there are (CR 702.33c, 601.2c).
    KicksPastTheTargets,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TargetCountIgnoresMax, "target-count-ignores-max"),
    (M::TargetCountDoneEarly, "target-count-done-early"),
    (M::XWordAnyGoneFizzles, "target-count-any-gone-fizzles"),
    (M::UpToXNoneFizzles, "target-count-none-fizzles"),
    (M::TargetCountWindowIgnoresMode, "target-count-window-ignores-mode"),
    (M::XRunPicksNotRechecked, "x-run-picks-not-rechecked"),
    (M::KicksPastTheTargets, "kicks-past-the-targets"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TargetCountIgnoresMax,
        &["601.2c"],
        &[
            "a-real-x-target-word-takes-exactly-x-targets",
            "a-real-x-target-ability-takes-exactly-x-targets",
            "a-real-modal-x-target-word-takes-exactly-x-targets",
            "a-real-x-target-damage-spell-hits-creatures-and-players",
        ],
    ),
    (
        M::TargetCountDoneEarly,
        &["601.2c"],
        &[
            "a-real-x-target-word-takes-exactly-x-targets",
            "a-real-x-target-ability-takes-exactly-x-targets",
            "a-real-x-target-damage-spell-hits-creatures-and-players",
        ],
    ),
    (
        M::XWordAnyGoneFizzles,
        &["601.2c"],
        &[
            "an-x-target-spell-acts-on-the-targets-still-legal",
            "an-x-target-ability-acts-on-the-targets-still-legal",
        ],
    ),
    (
        M::UpToXNoneFizzles,
        &["107.3a"],
        &[
            "an-up-to-x-spell-with-no-target-still-resolves",
            "a-real-modal-up-to-x-target-word-left-unchosen-beside-its-other-mode-still-resolves",
        ],
    ),
    (
        M::TargetCountWindowIgnoresMode,
        &["601.2c", "700.2c"],
        &["an-x-word-of-an-unchosen-mode-leaves-x-free"],
    ),
    (
        M::XRunPicksNotRechecked,
        &["601.2c"],
        &["an-x-target-spell-leaves-a-pick-that-gained-hexproof"],
    ),
    (
        M::KicksPastTheTargets,
        &["702.33e", "115.1a"],
        &[
            "a-real-multikicked-spell-is-kicked-no-more-than-there-are-targets",
            "a-real-multikicked-damage-spell-is-kicked-once-less-than-its-targets",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TargetCountIgnoresMax, "gx-core::control::cast::count"),
    (M::TargetCountDoneEarly, "gx-core::control::cast::count"),
    (M::XWordAnyGoneFizzles, "gx-core::control::resolve"),
    (M::UpToXNoneFizzles, "gx-core::control::resolve"),
    (M::TargetCountWindowIgnoresMode, "gx-core::control::cast::count"),
    (M::XRunPicksNotRechecked, "gx-core::control::cast::run"),
    (M::KicksPastTheTargets, "gx-core::control::cast::run"),
];
