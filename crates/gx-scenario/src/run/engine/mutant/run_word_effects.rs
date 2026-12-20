// group: RunWordEffects + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::run_word_effects`: the wrong engines of a run
//! word's picks read as a set at resolution, for the moves and continuous effects a
//! spell or ability applies to more than eight targets (CR 601.2c, 608.2b, 611.2c;
//! `gx_core::exec::run_word`, Part of #4344).

group! {
    RunWordEffects;
    /// The set a run word reads at resolution holds only its first eight picks, as if
    /// it were eight registers wide: a ninth target is chosen but never affected
    /// (CR 601.2c, 608.2b).
    RunWordReadsEightPicks,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::RunWordReadsEightPicks, "run-word-reads-eight-picks")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RunWordReadsEightPicks,
    &["601.2c"],
    &[
        "a-real-x-spell-returns-nine-target-permanents-to-hand",
        "a-real-any-number-spell-pumps-and-untaps-nine-creatures",
        "a-real-any-number-spell-destroys-nine-chosen-creatures",
        "a-real-x-spell-returns-nine-creature-cards-to-the-battlefield",
        "a-real-x-spell-taps-nine-targets-and-its-caster-loses-nine-life",
        "a-real-x-spell-exiles-nine-cards-from-a-target-players-graveyard",
        "a-real-per-target-spell-doubles-counters-on-nine-creatures-and-pays-for-eight",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::RunWordReadsEightPicks, "gx-core::exec::run_word")];
