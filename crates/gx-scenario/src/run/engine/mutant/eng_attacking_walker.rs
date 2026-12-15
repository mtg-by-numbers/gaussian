// group: EngAttackingWalker + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attacking_walker`: the engine points
//! for "attacking you or a planeswalker you control" (CR 508.1b, 506.4c). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

#![allow(clippy::enum_variant_names)]

group! {
    EngAttackingWalker;
    /// The seat code never says an attacker attacks a planeswalker of the
    /// controller: only "attacking you" itself passes the filter (CR 506.4c).
    AttackingWalkerNotCounted,
    /// A planeswalker counts whoever controls it: an attacker of another
    /// player's planeswalker passes (CR 506.4c, 508.1b).
    AttackingWalkerAnyController,
    /// An opponent's planeswalker has no code: its attackers are not read as
    /// attacking an opponent's planeswalker (CR 506.4c, 508.1b).
    AttackingOpponentsWalkerNotCounted,
    /// The controller's own planeswalker reads as an opponent's: its attackers
    /// pass "attacking your opponents' planeswalkers" (CR 506.4c, 508.1b).
    AttackingYourWalkerIsAnOpponents,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackingWalkerNotCounted, "attacking-walker-not-counted"),
    (
        M::AttackingWalkerAnyController,
        "attacking-walker-any-controller",
    ),
    (
        M::AttackingOpponentsWalkerNotCounted,
        "attacking-opponents-walker-not-counted",
    ),
    (
        M::AttackingYourWalkerIsAnOpponents,
        "attacking-your-walker-is-an-opponents",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackingWalkerNotCounted,
        &["508.1b"],
        &[
            "attacking-you-or-your-planeswalker-is-a-legal-target",
            "two-attackers-at-you-and-your-planeswalker-draw-a-card",
        ],
    ),
    (
        M::AttackingWalkerAnyController,
        &["508.1b"],
        &[
            "attacking-you-or-your-planeswalker-is-a-legal-target",
            "a-real-attack-watcher-ignores-an-attack-on-anothers-planeswalker",
        ],
    ),
    (
        M::AttackingOpponentsWalkerNotCounted,
        &["508.1b"],
        &["a-real-pump-for-attackers-of-your-opponents-and-their-planeswalkers-skips-yours"],
    ),
    (
        M::AttackingYourWalkerIsAnOpponents,
        &["508.1b"],
        &["a-real-pump-for-attackers-of-your-opponents-and-their-planeswalkers-skips-yours"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackingWalkerNotCounted, "gx-core::control::combat"),
    (M::AttackingWalkerAnyController, "gx-core::control::combat"),
    (M::AttackingOpponentsWalkerNotCounted, "gx-core::control::combat"),
    (M::AttackingYourWalkerIsAnOpponents, "gx-core::control::combat"),
];
