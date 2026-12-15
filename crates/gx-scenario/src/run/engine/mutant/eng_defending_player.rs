// group: EngDefendingPlayer + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_defending_player`: the wrong compile
//! of "defending player" read as a player (CR 506.2, 508.5, 508.5a): a wrong
//! branch in `gx-compile` behind `toggle::on`.

group! {
    EngDefendingPlayer;
    /// The defending player compiles as the seat after the controller, the
    /// "next opponent", not the player this creature attacks: with two players
    /// attacked at once it picks the wrong one (wrong, CR 508.5a).
    DefendingPlayerIsNextOpponent,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DefendingPlayerIsNextOpponent,
    &["508.5a"],
    &[
        "a-real-attack-trigger-makes-only-the-attacked-player-lose-life",
        "a-real-attack-trigger-loses-life-for-the-player-its-attacker-was-attacking",
        "a-real-attack-watcher-loses-life-for-the-player-the-attacker-was-attacking",
        "a-real-attack-kind-watcher-loses-life-after-it-left-combat",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::DefendingPlayerIsNextOpponent, "gx-compile::routine::value")];

pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DefendingPlayerIsNextOpponent => "defending-player-is-next-opponent",
    }
}
