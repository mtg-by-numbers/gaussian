// group: RunWordReads + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::run_word_reads`: the wrong engines of a target word
//! whose number is read from the game, held as a run word past the eight places (CR
//! 601.2c, 602.2b, 603.3d; `gx_core::control::cast::run`, `gx_core::control::trigger::run`;
//! Part of #4344).

group! {
    RunWordReads;
    /// The number a run word reads from the game never bounds its picks: after the read
    /// number of picks another target is still offered (CR 601.2c, 602.2b).
    RunReadCountIgnored,
    /// A trigger's run word is held to the eight places the spread had: after eight
    /// picks no ninth target is asked (CR 603.3d, 601.2c).
    TriggerRunHeldToEight,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RunReadCountIgnored, "run-read-count-ignored"),
    (M::TriggerRunHeldToEight, "trigger-run-held-to-eight"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RunReadCountIgnored,
    &["601.2c"],
    &[
        "a-real-read-count-ability-destroys-nine-chosen-creatures",
        "a-real-activated-ability-chooses-as-many-targets-as-it-has-counters",
        "a-real-spell-chooses-as-many-targets-as-copies-of-it-are-buried",
        "a-real-trigger-chooses-as-many-targets-as-it-was-kicked",
    ],
), (
    M::TriggerRunHeldToEight,
    &["603.3d"],
    &["a-real-trigger-puts-counters-on-nine-chosen-creatures"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RunReadCountIgnored, "gx-core::control::cast::run"),
    (M::TriggerRunHeldToEight, "gx-core::control::trigger::run"),
];
