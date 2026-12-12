// group: EngDmgMembers + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_dmg_members`: the engine points of
//! "those creatures" of a combat damage trigger grouped by recipient (CR 510.2,
//! 603.2c, 608.2c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngDmgMembers;
    /// The group of a damage trigger holds the sources that hit every damaged
    /// player of the batch, not only its own recipient's (wrong, CR 510.2, 603.2c).
    DamageMembersOfEveryPlayer,
    /// The group of a damage trigger holds its first source only (wrong, CR 608.2c).
    DamageMembersLeaderOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DamageMembersOfEveryPlayer, "damage-members-of-every-player"),
    (M::DamageMembersLeaderOnly, "damage-members-leader-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DamageMembersOfEveryPlayer,
        &["603.2d"],
        &["the-creatures-that-hit-a-player-get-a-counter-each-and-one-card-is-drawn"],
    ),
    (
        M::DamageMembersLeaderOnly,
        &["603.2d"],
        &["the-creatures-that-hit-a-player-get-a-counter-each-and-one-card-is-drawn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DamageMembersOfEveryPlayer, "gx-core::trigger::group"),
    (M::DamageMembersLeaderOnly, "gx-core::trigger::dmgtrig"),
];
