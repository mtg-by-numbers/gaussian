// group: FaceDownHeld + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::face_down_held`: the top card of each
//! poisoned opponent's library exiled face down for one player to look at and
//! play (CR 406.3, 608.2c): the wrong lowering that visits every opponent, behind
//! `toggle::on("name")` in `gx-front::lower::players`, and the wrong branch of
//! the op that lets the card's owner look; and the wrong lowerings of an
//! instruction that names several players (CR 111.2, 608.2h). Compiled in a debug build only.

group! {
    FaceDownHeld;
    /// A set cut down to the players with enough poison is the whole set (CR
    /// 608.2c).
    MatchingPlayersIgnored,
    /// "Half their life" of each player of a set is the controller's life (CR 608.2h).
    ActingPlayerIsYou,
    /// Tokens two players each create go to the first of them alone (CR 111.2).
    TokensForTheFirstPlayerOnly,
    /// The player who exiled the card face down may look at it (CR 406.3).
    FaceDownExileShownToItsOwner,
    /// A card taken from a look and exiled face down is known to nobody (CR 406.3).
    LookTakeFaceDownUnseen,
    /// The player who may play a card face down in exile may not look at it (CR 406.3).
    PlayGrantHidesTheCards,
    /// What another player may play is the controller's to play (CR 601.3).
    PlayGrantToTheController,
}

/// The `gx_state::mutant::on` name the engine point turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::FaceDownExileShownToItsOwner,
    "face-down-exile-shown-to-its-owner",
)];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MatchingPlayersIgnored,
        &["406.3", "608.2h"],
        &[
            "a-hidden-card-taken-from-each-poisoned-opponent-is-shown-to-one-player",
            "a-real-spell-has-only-the-poisoned-opponents-lose-life",
        ],
    ),
    (
        M::ActingPlayerIsYou,
        &["608.2h"],
        &[
            "each-player-loses-a-third-of-their-own-life-as-it-enters",
            "each-opponent-loses-life-equal-to-what-they-lost-this-turn",
        ],
    ),
    (
        M::TokensForTheFirstPlayerOnly,
        &["111.2"],
        &[
            "you-and-a-target-opponent-each-create-a-token",
            "a-real-offering-gives-spirits-to-one-opponent-and-life-to-another",
            "a-real-offering-gives-one-opponent-both-of-its-parts",
        ],
    ),
    (
        M::FaceDownExileShownToItsOwner,
        &["406.3"],
        &[
            "a-card-exiled-face-down-is-shown-to-the-player-who-may-play-it-alone",
            "a-hidden-card-taken-from-each-poisoned-opponent-is-shown-to-one-player",
            "a-card-hidden-by-a-granted-damage-trigger-is-shown-to-one-player",
        ],
    ),
    (
        M::LookTakeFaceDownUnseen,
        &["406.3"],
        &["a-real-look-at-an-opponents-cards-hides-one-that-one-player-may-cast"],
    ),
    (M::PlayGrantHidesTheCards, &["406.3"], &["a-real-spell-lets-two-players-play-what-each-of-them-exiled"]),
    (M::PlayGrantToTheController, &["406.3"], &["a-real-spell-lets-two-players-play-what-each-of-them-exiled"]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MatchingPlayersIgnored, "gx-front::lower::players"),
    (M::ActingPlayerIsYou, "gx-front::lower::players"),
    (
        M::TokensForTheFirstPlayerOnly,
        "gx-front::lower::ability::unions",
    ),
    (M::FaceDownExileShownToItsOwner, "gx-core::exec::m1p_impulse"),
    (M::LookTakeFaceDownUnseen, "gx-compile::routine::m1p_look"),
    (M::PlayGrantHidesTheCards, "gx-compile::routine::cast_permit"),
    (M::PlayGrantToTheController, "gx-compile::routine::cast_permit"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table is
/// built (`None` for the engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::MatchingPlayersIgnored => Some("matching-players-ignored"),
        M::ActingPlayerIsYou => Some("acting-player-is-you"),
        M::TokensForTheFirstPlayerOnly => Some("tokens-for-the-first-player-only"),
        M::LookTakeFaceDownUnseen => Some("look-take-face-down-unseen"),
        M::PlayGrantHidesTheCards => Some("play-grant-hides-the-cards"),
        M::PlayGrantToTheController => Some("play-grant-to-the-controller"),
        M::FaceDownExileShownToItsOwner => None,
    }
}
