// group: EachDefender + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::each_defender`: wrong readings of what each attacking creature's own
//! defending player has (CR 508.1b, 508.5a). Each variant is a one-line wrong branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    EachDefender;
    /// The attacker's controller is asked, not its defending player (wrong, CR 508.5a).
    DefenderIsController,
    /// A creature that attacks a planeswalker attacks a player (wrong, CR 508.1b).
    PlaneswalkerIsPlayer,
    /// Each opponent's count reads creatures attacking any opponent (wrong, CR 608.2c).
    BoundDefenderIsAnyOpponent,
}

/// No wrong reading is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong readings: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DefenderIsController,
        &["508.5a"],
        &[
            "each-real-attacker-counts-its-own-defending-players-lands",
            "a-real-leader-counts-the-creatures-of-each-attacked-player",
        ],
    ),
    (
        M::PlaneswalkerIsPlayer,
        &["508.1b"],
        &["a-real-leader-counts-the-creatures-of-each-attacked-player"],
    ),
    (
        M::BoundDefenderIsAnyOpponent,
        &["508.3d"],
        &["a-real-enchantment-has-each-opponent-lose-life-for-those-attacking-them"],
    ),
];

/// The module each wrong reading breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DefenderIsController, "gx-compile::routine::value"),
    (M::PlaneswalkerIsPlayer, "gx-front::lower::filter"),
    (M::BoundDefenderIsAnyOpponent, "gx-front::lower::filter"),
];

/// The toggle name a wrong reading turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DefenderIsController => "each-defender-is-the-controller",
        M::PlaneswalkerIsPlayer => "attacking-a-player-is-attacking",
        M::BoundDefenderIsAnyOpponent => "attacking-bound-player-is-any-opponent",
    }
}
