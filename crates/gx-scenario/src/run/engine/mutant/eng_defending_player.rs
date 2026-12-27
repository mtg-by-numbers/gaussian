// group: EngDefendingPlayer + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_defending_player`: the wrong compile
//! of "defending player" read as a player (CR 506.2, 508.5, 508.5a), and of an attack on
//! one of your opponents (CR 508.3a): each a wrong branch behind `toggle::on`.

group! {
    EngDefendingPlayer;
    /// The defending player compiles as the seat after the controller, the
    /// "next opponent", not the player this creature attacks: with two players
    /// attacked at once it picks the wrong one (wrong, CR 508.5a).
    DefendingPlayerIsNextOpponent,
    /// "Attacks one of your opponents" hears an attack on anyone (wrong, CR 508.3a).
    OpponentAttackHearsEveryAttack,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DefendingPlayerIsNextOpponent,
        &["508.5a"],
        &[
            "a-real-attack-trigger-makes-only-the-attacked-player-lose-life",
            "a-real-attack-trigger-loses-life-for-the-player-its-attacker-was-attacking",
            "a-real-attack-watcher-loses-life-for-the-player-the-attacker-was-attacking",
            "a-real-attack-kind-watcher-loses-life-after-it-left-combat",
        ],
    ),
    (
        M::OpponentAttackHearsEveryAttack,
        &["508.3a"],
        &["a-real-watcher-hears-only-the-attacks-on-its-controllers-opponents"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DefendingPlayerIsNextOpponent, "gx-compile::routine::value"),
    (M::OpponentAttackHearsEveryAttack, "gx-front::lower::atkdef"),
];

pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DefendingPlayerIsNextOpponent => "defending-player-is-next-opponent",
        M::OpponentAttackHearsEveryAttack => "attacks-an-opponent-hears-every-attack",
    }
}
