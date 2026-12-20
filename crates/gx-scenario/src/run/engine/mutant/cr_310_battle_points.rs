// group: Cr310BattlePoints + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_310_battle_points`: engine points for the
//! battle rules (CR 310.1, 310.2, 310.4c, 310.7, 310.8, 310.10, 310.12, 310.12b,
//! 704.5v) that store-rewriting wrong engines used to prove (#6230). Each variant
//! turns on one `gx_state::mutant` point, a one-line wrong branch where `gx-core`
//! and `gx-view` decide the rule. Compiled in a debug build only.

group! {
    Cr310BattlePoints;
    /// A battle card is cast at instant speed (CR 310.1).
    BattleCastAtInstantSpeed,
    /// A resolving battle spell goes to the graveyard (CR 310.2).
    BattleSpellToGraveyard,
    /// A battle stays attached to a permanent (CR 310.10).
    BattleKeepsItsHost,
    /// No battle is a Siege (CR 310.7, 310.12, 310.12b, 704.5v).
    SiegeSubtypeIgnored,
    /// A non-Siege battle at 0 defense stays on the battlefield (CR 310.8).
    BattleZeroDefenseStays,
    /// The defense counters on a battle are no defense (CR 310.4c).
    BattleDefenseNotCounters,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BattleCastAtInstantSpeed, "battle-cast-at-instant-speed"),
    (M::BattleSpellToGraveyard, "battle-spell-to-graveyard"),
    (M::BattleKeepsItsHost, "battle-stays-attached"),
    (M::SiegeSubtypeIgnored, "siege-subtype-ignored"),
    (M::BattleZeroDefenseStays, "battle-zero-defense-ignored"),
    (M::BattleDefenseNotCounters, "battle-defense-not-counters"),
];

/// The Siege point is rule-wide: every scenario that cites one of its ids must fail
/// under it. The others are claim-scoped.
pub const ALL: &[(M, &[&str])] = &[(
    M::SiegeSubtypeIgnored,
    &["310.7", "310.12", "310.12b", "704.5v"],
)];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BattleCastAtInstantSpeed,
        &["310.1"],
        &["a-battle-is-not-cast-in-the-upkeep"],
    ),
    (
        M::BattleSpellToGraveyard,
        &["310.2"],
        &["a-battle-spell-enters-under-its-controllers-control"],
    ),
    (
        M::BattleKeepsItsHost,
        &["310.10"],
        &["a-battle-cannot-stay-attached"],
    ),
    (
        M::BattleZeroDefenseStays,
        &["310.8"],
        &["a-battle-with-no-defense-is-put-into-the-graveyard"],
    ),
    (
        M::BattleDefenseNotCounters,
        &["310.4c"],
        &["a-battles-defense-off-the-battlefield-is-printed"],
    ),
];
