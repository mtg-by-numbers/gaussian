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
    /// "A player attacks one or more of your opponents" hears an attack on anyone (wrong, CR 508.3e).
    OpponentsAttackedHearsEveryAttack,
    /// "With creatures with total power N or greater" is not asked for (wrong, CR 508.3d).
    AttackPowerNotAsked,
    /// "For the first time each turn" of an attack as a group is not asked for (wrong, CR 508.3d, 603.2).
    FirstGroupAttackHearsEach,
    /// An intervening "if" beside what an ability asks of the attack is not read (wrong, CR 603.4).
    IfBesideAttackUnread,
    /// "Defending player's graveyard" in an attack trigger omits the defending-player owner filter
    /// and offers cards from other players' graveyards (wrong, CR 506.2, 508.5).
    DefendingYardAllowsAnyOwner,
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
    (
        M::OpponentsAttackedHearsEveryAttack,
        &["508.3e"],
        &["a-real-creature-pays-nobody-for-an-attack-on-its-controller-alone"],
    ),
    (
        M::AttackPowerNotAsked,
        &["508.3d"],
        &[
            "a-real-enchantment-turns-nothing-up-for-an-attack-of-power-five",
            "a-real-creature-counts-no-attack-that-came-to-power-twelve-later",
        ],
    ),
    (
        M::FirstGroupAttackHearsEach,
        &["508.3d"],
        &[
            "a-real-creature-adds-one-combat-for-the-first-attack-of-power-twelve",
            "a-real-creature-that-came-after-the-first-attack-of-power-twelve-adds-no-combat",
        ],
    ),
    (
        M::IfBesideAttackUnread,
        &["603.4"],
        &[
            "a-real-enchantment-adds-a-combat-phase-after-the-first-attack-alone-only",
            "a-real-creature-stays-in-a-graveyard-of-six-cards",
        ],
    ),
    (
        M::DefendingYardAllowsAnyOwner,
        &["508.5"],
        &["a-real-aura-reanimates-from-defending-players-graveyard-tapped-and-attacking"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DefendingPlayerIsNextOpponent, "gx-compile::routine::value"),
    (M::OpponentAttackHearsEveryAttack, "gx-front::lower::atkdef"),
    (M::OpponentsAttackedHearsEveryAttack, "gx-front::lower::ability::event"),
    (M::AttackPowerNotAsked, "gx-front::lower::history"),
    (M::FirstGroupAttackHearsEach, "gx-front::lower::history"),
    (M::IfBesideAttackUnread, "gx-compile::layout::atkwith"),
    (M::DefendingYardAllowsAnyOwner, "gx-front::lower::filter"),
];

pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DefendingPlayerIsNextOpponent => "defending-player-is-next-opponent",
        M::OpponentAttackHearsEveryAttack => "attacks-an-opponent-hears-every-attack",
        M::OpponentsAttackedHearsEveryAttack => "opponents-attacked-hears-every-attack",
        M::AttackPowerNotAsked => "attack-power-not-asked",
        M::FirstGroupAttackHearsEach => "first-group-attack-hears-each",
        M::IfBesideAttackUnread => "if-beside-attack-unread",
        M::DefendingYardAllowsAnyOwner => "defending-yard-allows-any-owner",
    }
}
