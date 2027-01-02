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
    /// What another player may play is the controller's to play (CR 601.3).
    PlayGrantToTheController,
    /// Spells cast by a permission cost one mana more, whatever its text says (wrong, CR 601.2f).
    PermitCostsOneMore,
    /// What costs an opponent more costs the ability's controller more too (wrong, CR 601.2f).
    DearerForAnOpponentIsForEach,
    /// Of the cards that each player exiled, every one of them may play them all (wrong, CR 601.2f: each pays for their own).
    PlayGrantToEachForAll,
    /// A land that a permission has enter tapped enters untapped (wrong, CR 614.1d).
    PermitLandEntersUntapped,
    /// Nobody may look at a card exiled face down that its exiler may look at without playing it (CR 406.3).
    ExiledCardsUnseen,
    /// "That player" of a trigger in an opponent's turn is its own controller (wrong lowering, CR 102.1).
    TheirTurnNamesYou,
    /// Every player looks at the cards exiled with a permanent that shows them to its controller (CR 406.3).
    ExiledLookedAtByAll,
    /// A listed card is priced as if the player who may cast it owned it (CR 601.2f).
    ListedOwnerUnread,
    /// A property of a card exiled with the source reads as 0 (wrong lowering, CR 607.2a, 607.3).
    LinkedExilePropertyZero,
    /// Of several cards exiled with the source one card's mana value is taken, not their sum (wrong lowering,
    /// CR 607.3).
    LinkedExileManaValueOfOne,
    /// `TAKE_TOP` with `TAKE_GRAVEYARD` reads the library instead of the graveyard (CR 404.2).
    TakeGraveyardReadsLibrary,
    /// `TAKE_TOP` with bottom flag reads from the top instead of the bottom (CR 401.1, 404.2).
    TakeBottomReadsTop,
    /// Filtered `ObjSet::Top` only tests the very top card instead of scanning (CR 404.2).
    TakeFilteredOnlyChecksTopCard,
    /// `PERMIT` on a face-down exiled card does not let the permitted player look at it (CR 406.3).
    PermitFaceDownNotShownToPlayer,
    /// Search-put to face-down exile exiles face up instead (CR 406.3).
    SearchExileFaceDownIsFaceUp,
    /// A permission over an event's exiled group ends this turn instead of end of your next turn (CR 611.2a).
    EventGroupPermitThisTurnOnly,
    /// `move_this_way` sets `FOUND_IN_PUBLIC` even for "cards put there this way" / hand moves (CR 400.7j, 614.6).
    MoveThisWayFindsRedirected,
}

/// The `gx_state::mutant::on` name the engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FaceDownExileShownToItsOwner, "face-down-exile-shown-to-its-owner"),
    (M::ExiledLookedAtByAll, "exiled-looked-at-by-all"),
    (M::ListedOwnerUnread, "listed-owner-unread"),
    (M::TakeGraveyardReadsLibrary, "take-graveyard-reads-library"),
    (M::TakeBottomReadsTop, "take-bottom-reads-top"),
    (M::PermitFaceDownNotShownToPlayer, "permit-face-down-not-shown-to-player"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MatchingPlayersIgnored,
        &["101.4", "406.3", "608.2h"],
        &[
            "a-hidden-card-taken-from-each-poisoned-opponent-is-shown-to-one-player",
            "a-real-spell-has-only-the-poisoned-opponents-lose-life",
            "a-real-creature-lets-each-other-player-draw-as-one-casts-a-noncreature-spell",
            "a-real-goblin-entry-flips-uncalled-coins-and-tails-players-sacrifice-together",
            "a-real-spell-damages-white-creatures-and-each-player-controlling-one-once",
            "a-real-spell-damages-nobody-when-no-white-creatures-exist",
            "a-real-discard-spell-makes-players-who-didnt-discard-a-creature-lose-life",
            "a-real-escape-giant-makes-opponents-who-didnt-discard-a-nonland-lose-life",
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
        &["a-real-look-hides-two-cards-and-casts-a-noncreature-spell-of-them"],
    ),
    (M::PlayGrantToEachForAll, &["601.2f"], &["a-real-angel-has-each-opponents-card-cost-one-more"]),
    (M::DearerForAnOpponentIsForEach, &["601.2f"], &["a-real-partition-costs-its-caster-nothing-more"]),
    (M::PermitCostsOneMore, &["601.2f"], &["a-real-cleric-has-the-exiled-card-cost-two-more", "a-real-siege-has-the-exiled-card-cost-two-more"]),
    (M::PermitLandEntersUntapped, &["305.1"], &["a-real-angel-has-the-land-of-an-opponent-enter-tapped"]),
    (M::PlayGrantToTheController, &["406.3"], &["a-real-spell-lets-two-players-play-what-each-of-them-exiled"]),
    (
        M::ExiledCardsUnseen,
        &["406.3"],
        &[
            "a-real-planeswalker-hides-a-card-until-its-token-leaves",
        ],
    ),
    (
        M::TheirTurnNamesYou,
        &["406.3"],
        &["a-real-faerie-hides-a-card-of-the-player-whose-turn-it-is"],
    ),
    (
        M::ExiledLookedAtByAll,
        &["406.3"],
        &[
            "a-real-creature-has-the-player-it-damaged-exile-a-card-for-its-controller",
            "a-real-enchantment-shows-its-player-seven-cards-to-play-from-exile",
        ],
    ),
    (
        M::ListedOwnerUnread,
        &["406.3"],
        &["a-real-creature-makes-another-players-hidden-card-castable-with-one-mana-less"],
    ),
    (
        M::LinkedExileManaValueOfOne,
        &["607.3"],
        &[
            "a-real-imprint-counts-each-card-still-exiled-and-no-card-that-left",
            "a-real-imprint-of-two-creature-cards-costs-the-sum-of-their-mana-values",
            "a-real-imprint-of-two-creature-cards-is-not-offered-for-the-larger-mana-value",
            "a-real-leaver-makes-one-token-the-size-of-both-cards-it-exiled",
            "a-real-second-imprint-artifact-counts-only-the-card-it-exiled",
            "a-real-token-copy-of-a-leaver-is-sized-by-its-own-exiled-card-only",
        ],
    ),
    (
        M::LinkedExilePropertyZero,
        &["607.2a"],
        &[
            "a-real-vampire-exiles-until-it-leaves-and-pumps-by-exiled-power",
            "a-real-saga-exiles-a-graveyard-permanent-and-reads-its-mana-value",
            "a-real-imprint-of-one-creature-card-costs-its-mana-value",
        ],
    ),
    (
        M::TakeGraveyardReadsLibrary,
        &["404.2"],
        &[
            "a-real-digger-puts-the-top-graveyard-card-on-the-bottom-of-library",
            "a-real-shallow-reanimate-returns-the-top-creature-below-noncreatures",
            "a-real-upkeep-ghoul-exiles-top-graveyard-creature-or-sacrifices",
        ],
    ),
    (
        M::TakeBottomReadsTop,
        &["404.2"],
        &[
            "a-real-furnace-exiles-the-bottom-card-of-target-players-graveyard",
        ],
    ),
    (
        M::TakeFilteredOnlyChecksTopCard,
        &["404.2"],
        &[
            "a-real-shallow-reanimate-returns-the-top-creature-below-noncreatures",
            "a-real-upkeep-ghoul-exiles-top-graveyard-creature-or-sacrifices",
            "a-real-buyback-reanimate-returns-top-creature-with-haste",
            "a-real-death-griffin-exiles-itself-and-returns-top-graveyard-creature",
            "a-real-unblocked-dancer-reanimates-defending-players-top-creature",
        ],
    ),
    (
        M::PermitFaceDownNotShownToPlayer,
        &["406.3"],
        &["a-real-grasp-exiles-opponent-card-face-down-and-lets-you-play-it"],
    ),
    (
        M::SearchExileFaceDownIsFaceUp,
        &["406.3"],
        &["a-real-grasp-exiles-opponent-card-face-down-and-lets-you-play-it"],
    ),
    (
        M::EventGroupPermitThisTurnOnly,
        &["406.1"],
        &["a-real-creature-lets-you-play-cards-exiled-from-opponents-libraries-with-any-mana"],
    ),
    (
        M::MoveThisWayFindsRedirected,
        &["903.9b"],
        &[
            "a-real-commander-that-goes-to-the-command-zone-instead-was-not-returned-to-hand",
            "a-real-commander-that-goes-home-makes-no-token-for-a-permanent-returned",
            "a-real-commander-that-goes-home-costs-no-life-for-a-card-put-into-the-hand",
        ],
    ),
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
    (M::PlayGrantToTheController, "gx-compile::routine::cast_permit"),
    (M::PermitCostsOneMore, "gx-compile::casting"),
    (M::DearerForAnOpponentIsForEach, "gx-front::lower::player_rule::named"),
    (M::PlayGrantToEachForAll, "gx-compile::routine::cast_permit"),
    (M::PermitLandEntersUntapped, "gx-compile::routine::cast_permit"),
    (M::ExiledCardsUnseen, "gx-compile::routine::cast_permit"),
    (M::TheirTurnNamesYou, "gx-front::lower::atkdef"),
    (M::ExiledLookedAtByAll, "gx-core::control::cast::origin::top_permit::look"),
    (M::ListedOwnerUnread, "gx-core::control::cast::costmods"),
    (M::LinkedExilePropertyZero, "gx-front::lower::arith"),
    (M::LinkedExileManaValueOfOne, "gx-front::lower::arith"),
    (M::TakeGraveyardReadsLibrary, "gx-core::exec::sets"),
    (M::TakeBottomReadsTop, "gx-core::exec::sets"),
    (M::TakeFilteredOnlyChecksTopCard, "gx-compile::routine::each_obj"),
    (M::PermitFaceDownNotShownToPlayer, "gx-core::exec::may_cast"),
    (M::SearchExileFaceDownIsFaceUp, "gx-compile::routine::library"),
    (M::EventGroupPermitThisTurnOnly, "gx-front::lower::player_rule::named"),
    (M::MoveThisWayFindsRedirected, "gx-compile::routine::sacrifice"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table is
/// built (`None` for the engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::MatchingPlayersIgnored => Some("matching-players-ignored"),
        M::ActingPlayerIsYou => Some("acting-player-is-you"),
        M::TokensForTheFirstPlayerOnly => Some("tokens-for-the-first-player-only"),
        M::LookTakeFaceDownUnseen => Some("look-take-face-down-unseen"),
        M::PlayGrantToTheController => Some("play-grant-to-the-controller"),
        M::PlayGrantToEachForAll => Some("play-grant-to-each-for-all"),
        M::DearerForAnOpponentIsForEach => Some("dearer-for-an-opponent-is-for-each"),
        M::PermitCostsOneMore => Some("permit-costs-one-more"),
        M::PermitLandEntersUntapped => Some("permit-land-enters-untapped"),
        M::ExiledCardsUnseen => Some("exiled-cards-unseen"),
        M::TheirTurnNamesYou => Some("their-turn-names-you"),
        M::LinkedExilePropertyZero => Some("linked-exile-property-zero"),
        M::LinkedExileManaValueOfOne => Some("linked-exile-mana-value-of-one"),
        M::TakeFilteredOnlyChecksTopCard => Some("take-filtered-only-checks-top-card"),
        M::SearchExileFaceDownIsFaceUp => Some("search-exile-face-down-is-face-up"),
        M::FaceDownExileShownToItsOwner
        | M::ExiledLookedAtByAll
        | M::ListedOwnerUnread
        | M::TakeGraveyardReadsLibrary
        | M::TakeBottomReadsTop
        | M::PermitFaceDownNotShownToPlayer => None,
        M::EventGroupPermitThisTurnOnly => Some("event-group-permit-this-turn-only"),
        M::MoveThisWayFindsRedirected => Some("move-this-way-finds-redirected"),
    }
}
