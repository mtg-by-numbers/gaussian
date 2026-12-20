// group: RunWordSets + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::run_word_sets`: the wrong engines of a run word's
//! picks moved as one set that a later instruction reads as the cards moved, for the
//! spells whose word acts beside other effects (CR 601.2c, 608.2c; `gx_core::exec::sets`,
//! Part of #4344).

group! {
    RunWordSets;
    /// `MOVE_SET` stages only the first eight members of its set, as if the cards moved
    /// were eight registers wide: a ninth pick stays where it was and is not counted
    /// among the cards moved (CR 601.2c, 608.2c).
    MoveSetStagesEight,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::MoveSetStagesEight, "move-set-stages-eight")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MoveSetStagesEight,
    &["601.2c"],
    &[
        "a-real-x-spell-exiles-nine-creature-cards-and-makes-a-token-for-each",
        "a-real-x-spell-exiles-nine-cards-from-a-target-players-graveyard",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::MoveSetStagesEight, "gx-core::exec::sets")];
