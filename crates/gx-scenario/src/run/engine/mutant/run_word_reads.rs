// group: RunWordReads + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::run_word_reads`: the wrong engines of a target word
//! whose number is read from the game, held as a run word past the eight places (CR
//! 601.2c, 601.2d, 602.2b, 603.3d; `gx_core::control::cast::run`,
//! `gx_core::control::trigger::run`, `gx_core::control::cast::divide`,
//! `gx_core::exec::run_word`; Part of #4344).

group! {
    RunWordReads;
    /// The number a run word reads from the game never bounds its picks: after the read
    /// number of picks another target is still offered (CR 601.2c, 602.2b).
    RunReadCountIgnored,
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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RunReadCountIgnored, "run-read-count-ignored"),
    (M::TriggerRunHeldToEight, "trigger-run-held-to-eight"),
    (M::DividedRunHeldToSeven, "divided-run-held-to-seven"),
    (M::RunSharesSwapped, "run-shares-swapped"),
    (M::ExactNumberShort, "trigger-exact-number-short"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RunReadCountIgnored,
        &["601.2c"],
        &[
            "a-real-read-count-ability-destroys-nine-chosen-creatures",
            "a-real-activated-ability-chooses-as-many-targets-as-it-has-counters",
            "a-real-spell-chooses-as-many-targets-as-copies-of-it-are-buried",
            "a-real-trigger-chooses-as-many-targets-as-it-was-kicked",
            "a-real-divided-damage-among-any-number-of-targets-stops-at-the-amount",
            "a-real-divided-damage-ends-its-targets-at-an-amount-of-nine",
        ],
    ),
    (
        M::TriggerRunHeldToEight,
        &["603.3d"],
        &[
            "a-real-trigger-puts-counters-on-nine-chosen-creatures",
            "a-real-trigger-shuffles-nine-cards-from-a-target-players-graveyard",
        ],
    ),
    (
        M::DividedRunHeldToSeven,
        &["601.2d"],
        &["a-real-divided-damage-gives-each-of-nine-targets-its-share"],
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
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RunReadCountIgnored, "gx-core::control::cast::run"),
    (M::TriggerRunHeldToEight, "gx-core::control::trigger::run"),
    (M::DividedRunHeldToSeven, "gx-core::control::cast::divide"),
    (M::RunSharesSwapped, "gx-core::exec::run_word"),
    (M::ExactNumberShort, "gx-core::control::trigger::run"),
];
