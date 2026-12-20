// group: RunWordReads + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::run_word_reads`: the wrong engines of a target word
//! whose number is read from the game, held as a run word past the eight places (CR
//! 601.2c, 602.2b, 603.3d; `gx_core::control::cast::run`, Part of #4344).

group! {
    RunWordReads;
    /// The number a run word reads from the game never bounds its picks: after the read
    /// number of picks another target is still offered (CR 601.2c, 602.2b).
    RunReadCountIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::RunReadCountIgnored, "run-read-count-ignored")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RunReadCountIgnored,
    &["601.2c"],
    &[
        "a-real-read-count-ability-destroys-nine-chosen-creatures",
        "a-real-activated-ability-chooses-as-many-targets-as-it-has-counters",
        "a-real-spell-chooses-as-many-targets-as-copies-of-it-are-buried",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::RunReadCountIgnored, "gx-core::control::cast::run")];
