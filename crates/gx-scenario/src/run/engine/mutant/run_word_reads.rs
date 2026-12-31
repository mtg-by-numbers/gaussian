// group: RunWordReads + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::run_word_reads`: the wrong engines of a target word
//! whose number is read from the game, held as a run word past the eight places (CR
//! 601.2c, 601.2d, 602.2b, 603.3d; `gx_core::control::cast::run`,
//! `gx_core::control::trigger::run`, `gx_core::control::cast::divide`,
//! `gx_core::exec::run_word`; Part of #4344).

group! {
    RunWordReads;
    /// A trigger's run word is held to the eight places the spread had: after eight
    /// picks no ninth target is asked (CR 603.3d, 601.2c).
    TriggerRunHeldToEight,
    /// A spell that divides an amount read as it is cast over a run word holds the word to
    /// the seven places the old spread gave it: no eighth pick is offered, though the amount
    /// and the candidates allow it (CR 601.2c, 601.2d).
    DividedRunHeldToSeven,
    /// `RUN_SHARE` reads the share of the neighbouring entry of the targets run (`e ^ 1`),
    /// so the divided amount lands swapped between the picks (CR 601.2d, 608.2b).
    RunSharesSwapped,
    /// A trigger that needs exactly the number read is not removed with fewer targets to choose (CR 603.3d).
    ExactNumberShort,
    /// An X-target divided spell with a fixed total offers X past that total (CR 601.2d).
    DividedXIgnoresTotalCap,
    /// A variable-total divided spell with a fixed target cap ignores that cap (CR 601.2d).
    DividedCapIgnored,
    /// A "distribute up to N" division forces the last target to take all remaining counters (CR 601.2d).
    DivideAtMostForcesAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TriggerRunHeldToEight, "trigger-run-held-to-eight"),
    (M::DividedRunHeldToSeven, "divided-run-held-to-seven"),
    (M::RunSharesSwapped, "run-shares-swapped"),
    (M::ExactNumberShort, "trigger-exact-number-short"),
    (M::DividedXIgnoresTotalCap, "divided-x-ignores-total-cap"),
    (M::DividedCapIgnored, "divided-cap-ignored"),
    (M::DivideAtMostForcesAll, "divide-at-most-forces-all"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggerRunHeldToEight,
        &["603.3d", "115.1d"],
        &[
            "a-real-trigger-puts-counters-on-nine-chosen-creatures",
            "a-real-trigger-shuffles-nine-cards-from-a-target-players-graveyard",
            "a-real-ooze-doubles-the-counters-of-nine-other-targets",
            "a-real-attacker-doubles-the-counters-of-nine-target-permanents",
        ],
    ),
    (
        M::DividedRunHeldToSeven,
        &["601.2c", "601.2d"],
        &[
            "a-real-divided-damage-gives-each-of-nine-targets-its-share",
            "a-real-spirit-divides-eight-counters-among-eight-creatures",
        ],
    ),
    (
        M::RunSharesSwapped,
        &["601.2d"],
        &[
            "a-real-divided-damage-gives-each-of-nine-targets-its-share",
            "a-real-divided-damage-among-any-number-of-targets-deals-each-of-six-its-share",
            "a-real-divided-damage-among-any-number-of-targets-gives-each-its-share",
        ],
    ),
    (
        M::ExactNumberShort,
        &["603.3d"],
        &["a-real-entry-trigger-with-fewer-creatures-than-targets-is-removed"],
    ),
    (
        M::DividedXIgnoresTotalCap,
        &["601.2d"],
        &["a-real-x-target-divided-damage-caps-x-at-eight-and-keeps-shares"],
    ),
    (
        M::DividedCapIgnored,
        &["601.2d"],
        &[
            "a-real-conditional-divided-damage-doubles-at-six-and-caps-at-two-targets",
            "a-real-copy-of-a-divided-spell-gives-new-targets-its-shares",
        ],
    ),
    (
        M::DivideAtMostForcesAll,
        &["601.2d"],
        &["a-real-end-step-trigger-distributes-up-to-life-gained-counters"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggerRunHeldToEight, "gx-core::control::trigger::run"),
    (M::DividedRunHeldToSeven, "gx-core::control::cast::divide"),
    (M::RunSharesSwapped, "gx-core::exec::run_word"),
    (M::ExactNumberShort, "gx-core::control::trigger::run"),
    (M::DividedXIgnoresTotalCap, "gx-core::control::cast::count"),
    (M::DividedCapIgnored, "gx-core::control::cast::divide"),
    (M::DivideAtMostForcesAll, "gx-core::control::cast::announce"),
];
