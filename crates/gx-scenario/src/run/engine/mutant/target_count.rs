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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TargetCountIgnoresMax, "target-count-ignores-max"),
    (M::TargetCountDoneEarly, "target-count-done-early"),
    (M::XWordAnyGoneFizzles, "target-count-any-gone-fizzles"),
    (M::UpToXNoneFizzles, "target-count-none-fizzles"),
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
        ],
    ),
    (
        M::TargetCountDoneEarly,
        &["601.2c"],
        &[
            "a-real-x-target-word-takes-exactly-x-targets",
            "a-real-x-target-ability-takes-exactly-x-targets",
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
        &["an-up-to-x-spell-with-no-target-still-resolves"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TargetCountIgnoresMax, "gx-core::control::cast::count"),
    (M::TargetCountDoneEarly, "gx-core::control::cast::count"),
    (M::XWordAnyGoneFizzles, "gx-core::control::resolve"),
    (M::UpToXNoneFizzles, "gx-core::control::resolve"),
];
