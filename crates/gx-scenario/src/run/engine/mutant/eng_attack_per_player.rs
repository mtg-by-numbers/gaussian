// group: EngAttackPerPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attack_per_player`: the engine points
//! of "whenever one or more creatures you control attack a player" (CR 508.1b,
//! 508.3b, 603.2c; #4403). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngAttackPerPlayer;
    /// The row triggers once for the whole declaration, not once for each
    /// player attacked (CR 508.3b, 603.2c).
    OnceADeclaration,
    /// The row triggers once for each attacking creature, not once for each
    /// player attacked (CR 603.2c).
    OnceACreature,
    /// An attacker of a planeswalker counts as one of a player: the row's
    /// count and its triggers read a permanent as a defender (CR 508.1b, 508.3b).
    CountsWalkers,
    /// A planeswalker's attackers are a player of their own: the row triggers
    /// again for the player who controls it (CR 508.3b, 603.2c).
    WalkerOwnLeader,
    /// An opponents-only row also hears an attack on its own controller
    /// (CR 508.3a).
    OpponentsIncludeYou,
    /// A leader's group holds the attackers of every player, not its own
    /// (CR 603.2c).
    GroupOfEveryPlayer,
    /// The groups of all attacked players share one group's room of 32, so the last
    /// attackers of the last player are in no group (CR 508.3b, 603.2c).
    GroupsShareOneRoom,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::OnceADeclaration,
        "attack-per-player-once-a-declaration",
    ),
    (
        M::OnceACreature,
        "attack-per-player-once-a-creature",
    ),
    (
        M::CountsWalkers,
        "attack-per-player-counts-walkers",
    ),
    (
        M::WalkerOwnLeader,
        "attack-defender-walker-own-leader",
    ),
    (
        M::OpponentsIncludeYou,
        "attack-defender-opponents-include-you",
    ),
    (
        M::GroupOfEveryPlayer,
        "attack-group-of-every-player",
    ),
    (
        M::GroupsShareOneRoom,
        "attack-groups-share-one-room",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OnceADeclaration,
        &["508.3b"],
        &["one-or-more-attacking-a-player-triggers-once-for-each-player"],
    ),
    (
        M::OnceACreature,
        &["508.3b"],
        &["one-or-more-attacking-a-player-triggers-once-for-each-player"],
    ),
    (
        M::CountsWalkers,
        &["508.3b"],
        &["one-or-more-attacking-a-player-triggers-once-for-each-player"],
    ),
    (M::WalkerOwnLeader, &["508.3b"], &["a-batch-attacking-an-opponent-or-their-planeswalker-triggers-for-each-player"]),
    (M::OpponentsIncludeYou, &["508.3b"], &["a-batch-attacking-an-opponent-or-their-planeswalker-triggers-for-each-player"]),
    (M::GroupOfEveryPlayer, &["508.3b"], &["a-batch-attacking-an-opponent-or-their-planeswalker-triggers-for-each-player"]),
    (M::GroupsShareOneRoom, &["508.3b"], &["seventeen-attackers-of-each-of-two-players-are-all-in-their-own-group"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OnceADeclaration, "gx-core::trigger"),
    (M::OnceACreature, "gx-core::trigger"),
    (M::CountsWalkers, "gx-core::trigger"),
    (M::WalkerOwnLeader, "gx-core::trigger"),
    (M::OpponentsIncludeYou, "gx-core::trigger"),
    (M::GroupOfEveryPlayer, "gx-core::trigger"),
    (M::GroupsShareOneRoom, "gx-core::trigger::group"),
];
