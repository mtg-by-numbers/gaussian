// group: EngPotentialLoops + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_potential_loops`: the engine point for a mana ability whose
//! effect goes through a set beside its mana (CR 601.2g, 605.3a, 605.3b; #7458). Compiled in a debug
//! build only.

group! {
    EngPotentialLoops;
    /// A mana ability whose effect goes through a set, as "each opponent" or "the greatest power among"
    /// does, counts as adding nothing, so a spell that it pays for is hidden (wrong, CR 601.2g, 605.3b).
    PotentialLoopHidesTheMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::PotentialLoopHidesTheMana,
    "potential-loop-hides-the-mana",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PotentialLoopHidesTheMana,
    &["601.2g", "605.3b"],
    &[
        "a-land-that-gives-each-opponent-life-pays-for-a-real-spell",
        "a-creature-that-gives-life-beside-another-of-its-type-pays-for-a-real-spell",
        "a-commander-is-castable-with-mana-for-the-greatest-power-alone",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::PotentialLoopHidesTheMana,
    "gx-core::control::activate::potential::branch",
)];
