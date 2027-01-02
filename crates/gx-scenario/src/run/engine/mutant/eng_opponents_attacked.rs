// group: EngOpponentsAttacked + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_opponents_attacked`: the engine
//! points for the this-turn opponents-attacked tally (CR 508.6, 500.4). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngOpponentsAttacked;
    /// Each attacker adds its seat's bit, one already held too, so the
    /// number is of creatures and carries into other seats' bits (CR 508.6).
    OpponentsPerCreature,
    /// A creature declared against a planeswalker counts for the player that
    /// controls it (CR 508.1b, 508.6).
    WalkerCountsAsPlayer,
    /// Once a player has been attacked this turn, a later combat phase adds
    /// nothing (CR 500.4, 500.8).
    LaterCombatForgotten,
    /// The power of one attacker stands for the total power of an attack (wrong, CR 508.1).
    AttackPowerOfOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::OpponentsPerCreature,
        "opponents-attacked-counts-creatures",
    ),
    (
        M::WalkerCountsAsPlayer,
        "opponents-attacked-counts-walkers",
    ),
    (
        M::LaterCombatForgotten,
        "opponents-attacked-forgets-later-combat",
    ),
    (M::AttackPowerOfOne, "attack-power-of-one-attacker"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OpponentsPerCreature,
        &["508.6"],
        &["two-creatures-at-one-opponent-and-one-at-another-attack-two-opponents"],
    ),
    (
        M::WalkerCountsAsPlayer,
        &["508.6"],
        &["a-creature-at-a-planeswalker-attacks-no-player"],
    ),
    (
        M::LaterCombatForgotten,
        &["508.6"],
        &["a-second-combat-at-a-third-opponent-makes-three"],
    ),
    (
        M::AttackPowerOfOne,
        &["508.3d"],
        &["a-real-creature-adds-one-combat-for-the-first-attack-of-power-twelve"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OpponentsPerCreature, "gx-core::act::tally"),
    (M::WalkerCountsAsPlayer, "gx-core::act::tally"),
    (M::LaterCombatForgotten, "gx-core::act::tally"),
    (M::AttackPowerOfOne, "gx-core::act::tally"),
];
