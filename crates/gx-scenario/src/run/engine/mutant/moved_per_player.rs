// group: MovedPerPlayer + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::moved_per_player`: the wrong compiles of a step done
//! for each player whose cards a later step reads by player, and of the set an earlier
//! effect acted on (CR 101.4, 110.2a, 608.2c, 608.2h, 611.2c), each a branch behind
//! `toggle::on("name")` ([`toggle`] names it).

#![allow(clippy::enum_variant_names)]

group! {
    MovedPerPlayer;
    /// "Those permanents" are found again by the earlier effect's description (wrong,
    /// CR 611.2c): the ones that no longer fit it are missed.
    AffectedRereadLive,
    /// Each player reads what every player moved (wrong, CR 608.2c).
    PerPlayerReadsAllPlayers,
    /// The caster gets every player's cards (wrong, CR 110.2a).
    PerPlayerPutUnderCaster,
    /// Every player is asked, not only those who did the earlier step (wrong, CR 608.2c).
    PerPlayerAsksEveryone,
    /// One player's cards are discarded before the next has chosen (wrong, CR 101.4).
    PerPlayerDiscardsInTurn,
    /// The kinds of the discarded cards are read after the draws, when one can be in a
    /// hand again (wrong, CR 608.2h).
    PerPlayerKindsReadLate,
    /// "For each opponent who does" counts every opponent who was asked (wrong, CR 608.2c).
    AskedPlayersCountAsTakers,
    /// The same of an act that moves nothing: a player who declines counts (wrong, CR 608.2c).
    CountsAPlayerWhoDeclined,
    /// Each vote is counted for the first word (wrong, CR 701.38a).
    EachVoteIsForTheFirstWord,
    /// "Or the vote is tied" is not read, so a tie does nothing (wrong, CR 701.38).
    ATiedVoteDoesNothing,
    /// Every object that got a vote has the most votes (wrong, CR 701.38a).
    ObjectVotesNotCounted,
    /// Of objects tied for the most votes only one is taken (wrong, CR 701.38a).
    ObjectVoteTieIsBroken,
    /// Of colours tied for the most votes none has the most (wrong, CR 701.38a).
    TiedColoursLoseTheVote,
    /// "Any player may": the first player who accepts ends the asking (wrong, CR 118.12).
    StopsAskingAfterAPlayerPaid,
    /// "Any player may": each player does what they chose before the next is asked (wrong, CR 101.4).
    PaysBeforeTheNextIsAsked,
    /// "Any player may sacrifice two": a player who has one is asked as well (wrong, CR 118.3).
    OfferAskedOfWhoCannot,
    /// "Any player may sacrifice two": a player's go before the next is asked (wrong, CR 101.4).
    OfferTakenInTurn,
    /// "Any player may sacrifice two": when one of the two leaves the game while others are asked, the other
    /// goes and counts as paid (wrong, CR 118.3).
    OfferPaidInPart,
    /// "Any player may have you put that card into your hand" is asked though there is no card (wrong,
    /// CR 608.2d).
    OfferOfNothingAsked,
    /// "An opponent who ..." asks only the last opponent (wrong, CR 608.2h).
    SomePlayerIsTheLastOne,
    /// The set of players an earlier loop kept holds every player (wrong, CR 608.2c).
    KeptPlayersAreAll,
    /// An amount over several target players is the last one's alone (wrong, CR 608.2h).
    WordSumIsTheLastPlayers,
    /// A count of the target players who pass a test takes them all, tested or not (wrong, CR 608.2h).
    WordCountsAnyPlayerOfIt,
    /// Adding a departed player's seat bit poisons the kept-players mask (wrong, CR 800.4a).
    KeptDeadSeatPoisonsMask,
    /// "The greatest number of cards a player discarded this way" counts the hands once they are
    /// empty (wrong, CR 608.2h).
    HandsCountedAfterTheDiscards,
    /// "With mana value 2 or 3" takes the first number alone (wrong, CR 202.3).
    TheFirstNumberAlone,
    /// "If any of that damage was dealt by a Warrior" hears the damage of any creature (wrong,
    /// CR 510.3a).
    DamageDealtByUnread,
    /// "Whenever a creature deals damage" hears a creature card that deals damage from a graveyard
    /// (wrong, CR 109.2).
    DamageSourceAnyZone,
    /// A sticker put on a creature card in a graveyard is heard as one put on a creature (wrong, CR 109.2).
    StickerOnACardIsHeard,
    /// "Drawn this way" counts the draws of a player who drew instead (wrong, CR 614.6).
    DrawnThisWayByAnyone,
    /// "Each player other than that one creates" leaves out the ability's controller (wrong,
    /// CR 608.2h).
    TokensForAllButYou,
    /// A player's speed is read as 1, whatever it has risen to (wrong, CR 702.179d).
    SpeedIsAlwaysOne,
    /// "For each player, deals damage to that player and each creature they control" damages one
    /// player's after another's (wrong, CR 608.2f).
    SeatsDamagedInTurn,
    /// "Each player loses X unless they sacrifice" counts as paid at pick time rather than when
    /// the simultaneous moves happen (wrong, CR 118.3, 118.12a).
    UnlessPaidAtPick,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AffectedRereadLive,
        &["611.2c", "608.2h"],
        &[
            "a-real-spell-untaps-the-artifacts-it-took-control-of",
            "a-real-overloaded-spell-puts-counters-on-each-artifact-it-changed",
        ],
    ),
    (
        M::PerPlayerReadsAllPlayers,
        &["608.2h"],
        &[
            "a-real-spell-has-each-player-draw-one-less-than-they-discarded",
            "a-real-creature-has-each-player-who-sacrificed-none-discard",
            "a-real-creature-takes-life-only-from-the-opponents-who-sacrificed-nothing",
            "a-real-permanent-draws-for-the-opponents-who-put-no-land",
            "a-real-spell-has-each-player-draw-as-many-cards-as-they-discarded",
            "a-real-spell-deals-each-player-one-less-damage-for-each-card-they-discarded",
            "a-real-search-finds-a-land-for-each-player-whose-permanent-was-destroyed",
            "a-real-token-is-not-made-when-only-others-sacrificed",
            "a-real-card-is-drawn-for-each-opponent-who-did-not-discard-two-nonland-cards",
        ],
    ),
    (
        M::PerPlayerPutUnderCaster,
        &["400.7j"],
        &["a-real-spell-swaps-each-players-creatures-with-their-graveyard"],
    ),
    (
        M::PerPlayerAsksEveryone,
        &["608.2h"],
        &["a-real-creature-lets-only-the-players-who-discarded-search"],
    ),
    (
        M::PerPlayerDiscardsInTurn,
        &["101.4", "608.2h"],
        &[
            "a-real-creature-lets-only-the-players-who-discarded-search",
            "a-real-spell-has-each-player-draw-as-many-cards-as-they-discarded",
            "a-real-devil-attack-discards-at-random-in-one-event",
        ],
    ),
    (
        M::PerPlayerKindsReadLate,
        &["608.2h"],
        &["a-real-creature-counts-a-discarded-card-that-was-dredged-back"],
    ),
    (
        M::AskedPlayersCountAsTakers,
        &["608.2h"],
        &["a-real-spell-returns-one-more-creature-for-each-opponent-who-returned-one"],
    ),
    (
        M::EachVoteIsForTheFirstWord,
        &["701.38b"],
        &[
            "a-word-nobody-votes-for-counts-no-votes",
            "a-real-vote-gives-a-land-for-each-vote-and-a-card-back-for-each-other",
            "a-real-vote-takes-a-creature-for-each-vote-and-a-card-for-each-other",
        ],
    ),
    (
        M::ObjectVotesNotCounted,
        &["701.38b"],
        &[
            "a-real-vote-for-permanents-exiles-the-one-with-the-most-votes-alone",
            "a-real-vote-for-cards-in-a-graveyard-leaves-the-one-with-fewer-votes",
            "a-real-vote-of-eight-players-is-counted-for-each-permanent",
        ],
    ),
    (
        M::TiedColoursLoseTheVote,
        &["701.38b"],
        &["a-real-vote-for-colours-protects-from-both-that-are-tied"],
    ),
    (
        M::ObjectVoteTieIsBroken,
        &["701.38b"],
        &[
            "a-real-vote-for-permanents-exiles-each-one-that-is-tied-for-most",
            "a-real-vote-starts-with-its-caster-and-the-last-voter-breaks-the-tie",
            "a-real-vote-for-cards-in-a-graveyard-returns-those-tied-for-most",
        ],
    ),
    (
        M::ATiedVoteDoesNothing,
        &["701.38b"],
        &[
            "a-tied-vote-does-what-the-second-word-says",
            "a-real-council-returns-the-creatures-of-every-graveyard-or-destroys-all-others-on-a-tie",
            "a-real-council-shrinks-the-creatures-of-opponents-and-on-a-tie-takes-two-cards-of-each",
            "a-real-council-takes-a-turn-more-with-more-votes-and-draws-three-on-a-tie",
            "a-real-idol-destroys-all-that-is-no-land-with-more-votes-and-draws-on-a-tie",
        ],
    ),
    (
        M::CountsAPlayerWhoDeclined,
        &["101.4", "608.2h"],
        &[
            "a-real-permanent-makes-a-token-for-each-opponent-who-made-one",
            "a-real-chaplain-counts-the-opponents-who-investigated",
            "a-real-tempting-land-search-lets-opponents-join-and-shuffles-only-searchers",
            "a-real-tempting-land-search-with-no-opponents-joining-shuffles-only-caster",
        ],
    ),
    (
        M::HandsCountedAfterTheDiscards,
        &["701.9a"],
        &[
            "a-real-sorcery-draws-each-player-the-most-cards-one-of-them-discarded",
            "a-real-creature-ability-draws-each-player-the-most-cards-one-of-them-discarded",
        ],
    ),
    (
        M::TheFirstNumberAlone,
        &["202.1"],
        &[
            "a-real-enchantment-hears-a-creature-spell-of-mana-value-five",
            "a-real-hero-takes-an-equipment-of-mana-value-two-or-three-as-it-enters",
        ],
    ),
    (
        M::DamageDealtByUnread,
        &["510.1b"],
        &["a-real-creature-draws-nothing-for-combat-damage-no-warrior-dealt"],
    ),
    (
        M::StickerOnACardIsHeard,
        &["123.3"],
        &["a-real-sticker-on-a-card-in-the-graveyard-is-on-no-creature"],
    ),
    (
        M::DamageSourceAnyZone,
        &["603.2", "608.2h"],
        &[
            "a-real-pirate-card-cycled-from-a-hand-is-no-pirate-that-deals-damage",
            "a-real-permanent-that-dealt-damage-returns-and-a-cycled-card-does-not-count",
            "a-real-beast-answers-a-creature-and-not-a-creature-card-that-damages-it",
        ],
    ),
    (
        M::DrawnThisWayByAnyone,
        &["614.6"],
        &[
            "a-card-another-player-drew-instead-was-not-drawn-this-way",
            "two-cards-another-player-drew-instead-of-one-were-not-drawn-this-way",
            "an-opponent-whose-draw-its-controller-took-drew-no-card-this-way",
            "an-opponent-whose-draw-another-opponent-took-drew-no-card-this-way",
        ],
    ),
    (
        M::StopsAskingAfterAPlayerPaid,
        &["118.12"],
        &["a-real-spell-is-countered-though-two-players-pay-half-their-life"],
    ),
    (
        M::PaysBeforeTheNextIsAsked,
        &["101.4"],
        &["a-real-offer-of-a-sacrifice-moves-all-the-creatures-at-once"],
    ),
    (
        M::OfferAskedOfWhoCannot,
        &["118.12"],
        &[
            "a-real-offer-of-two-creatures-is-asked-of-each-who-has-two",
            "a-real-spell-is-countered-once-a-player-discards-three",
            "a-real-attacker-deals-no-damage-once-a-player-exiles-three-cards",
        ],
    ),
    (
        M::OfferPaidInPart,
        &["118.3"],
        &["a-real-offer-of-two-creatures-is-off-when-one-leaves-with-its-owner"],
    ),
    (
        M::OfferOfNothingAsked,
        &["608.2d"],
        &["a-real-search-of-an-empty-library-has-no-card-to-give"],
    ),
    (
        M::OfferTakenInTurn,
        &["101.4", "118.12"],
        &[
            "a-real-offer-of-two-creatures-is-asked-of-each-who-has-two",
            "a-real-spell-is-countered-once-a-player-discards-three",
            "a-real-kraken-is-tapped-by-an-opponents-tapped-creature",
        ],
    ),
    (
        M::SomePlayerIsTheLastOne,
        &["608.2h"],
        &[
            "a-real-spell-draws-more-when-one-opponent-has-four-more-cards",
            "a-real-permanent-spares-you-while-one-opponent-has-little-life",
        ],
    ),
    (
        M::KeptPlayersAreAll,
        &["101.4", "508.1b", "608.2h"],
        &[
            "a-real-devil-attack-has-controller-and-attacked-players-draw-and-discard",
            "a-real-upkeep-counters-offer-acts-together-and-bars-acceptors-attacking-you",
            "a-real-spell-damages-only-the-opponents-who-discarded-their-hand",
            "a-real-sweeper-draws-first-for-each-player-with-a-large-creature",
            "a-real-sweeper-makes-one-token-for-each-player-with-an-artifact",
            "a-real-permanent-mills-the-target-players-still-in-the-game",
            "a-real-permanent-has-only-the-target-players-discard",
            "a-real-permanent-exiles-only-the-graveyards-of-the-target-players",
            "a-real-spell-gives-the-target-players-the-same-number-of-its-controllers",
            "a-real-chaplain-counts-the-opponents-who-investigated",
            "a-real-mutant-gives-an-opponent-rad-counters-and-nobody-a-treasure",
            "a-real-hellion-has-the-players-with-the-most-lands-sacrifice-two",
            "a-real-scarecrow-damages-only-the-opponents-who-gave-nothing-up",
            "a-real-warlock-damages-only-the-opponents-who-gave-nothing-up",
            "a-real-sorcery-has-the-target-players-discard-by-the-greatest-mana-value",
            "a-real-enchantment-damages-an-opponent-with-four-cards-after-the-draw",
        ],
    ),
    (
        M::TokensForAllButYou,
        &["608.2h"],
        &[
            "a-real-exiled-creature-is-copied-by-every-player-but-its-controller",
            "a-real-exiled-permanent-is-copied-by-its-owner-when-another-player-controlled-it",
            "a-real-dragon-for-each-player-but-the-target",
            "a-real-dragon-for-the-one-other-player-of-two",
        ],
    ),
    (
        M::SpeedIsAlwaysOne,
        &["702.179f"],
        &[
            "a-real-enchantment-gives-life-equal-to-a-speed-of-one-then-two",
            "a-real-demon-reads-the-speed-as-its-ability-resolves",
        ],
    ),
    (
        M::SeatsDamagedInTurn,
        &["603.2c"],
        &[
            "a-real-sorcery-damages-every-player-and-their-creatures-at-once",
            "a-real-sorcerys-damage-to-every-player-is-one-gain-of-life",
        ],
    ),
    (
        M::WordSumIsTheLastPlayers,
        &["608.2h"],
        &[
            "a-word-of-three-players-sums-what-the-two-still-legal-control",
            "a-number-of-tokens-is-what-the-opponents-of-the-word-control-together",
            "a-copy-of-a-word-counts-the-opponents-of-the-player-who-copied-it",
            "tokens-count-the-creatures-there-as-the-word-is-followed",
        ],
    ),
    (
        M::WordCountsAnyPlayerOfIt,
        &["608.2h"],
        &[
            "a-discard-replaced-by-exile-is-still-a-discard",
            "an-empty-hand-is-counted-as-not-having-discarded",
            "the-threshold-is-read-for-a-land-and-a-split-card",
        ],
    ),
    (M::KeptPlayersAreAll, &["601.2c"], &["a-real-priest-has-the-target-players-lose-life-and-sacrifice"]),
    (
        M::UnlessPaidAtPick,
        &["118.12"],
        &[
            "a-player-whose-lent-sacrifice-goes-back-still-loses-life-under-unless",
            "a-player-whose-chosen-sacrifice-leaves-with-its-owner-still-loses-life-under-unless",
        ],
    ),
    (
        M::KeptDeadSeatPoisonsMask,
        &["800.4"],
        &["a-real-devil-attack-survives-departed-attacked-player"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AffectedRereadLive, "gx-compile::routine::affected"),
    (
        M::PerPlayerReadsAllPlayers,
        "gx-front::lower::results",
    ),
    (
        M::PerPlayerPutUnderCaster,
        "gx-compile::routine::players::gather",
    ),
    (
        M::PerPlayerAsksEveryone,
        "gx-compile::routine::players::together",
    ),
    (
        M::PerPlayerDiscardsInTurn,
        "gx-compile::routine::players::gather",
    ),
    (M::PerPlayerKindsReadLate, "gx-compile::routine::look_back"),
    (
        M::AskedPlayersCountAsTakers,
        "gx-front::lower::results",
    ),
    (
        M::EachVoteIsForTheFirstWord,
        "gx-front::lower::players::vote",
    ),
    (M::ATiedVoteDoesNothing, "gx-front::lower::players::vote"),
    (M::ObjectVotesNotCounted, "gx-compile::routine::pick"),
    (M::ObjectVoteTieIsBroken, "gx-compile::routine::pick"),
    (M::TiedColoursLoseTheVote, "gx-front::lower::players::vote"),
    (
        M::CountsAPlayerWhoDeclined,
        "gx-front::lower::players::took",
    ),
    (
        M::StopsAskingAfterAPlayerPaid,
        "gx-front::lower::players::willing",
    ),
    (
        M::PaysBeforeTheNextIsAsked,
        "gx-front::lower::players::willing",
    ),
    (
        M::OfferAskedOfWhoCannot,
        "gx-front::lower::players::willing",
    ),
    (
        M::OfferPaidInPart,
        "gx-compile::routine::players::gather",
    ),
    (
        M::OfferOfNothingAsked,
        "gx-front::lower::players::willing",
    ),
    (
        M::OfferTakenInTurn,
        "gx-compile::routine::players::gather",
    ),
    (
        M::SomePlayerIsTheLastOne,
        "gx-compile::routine::players",
    ),
    (M::KeptPlayersAreAll, "gx-compile::routine::players::kept"),
    (M::WordSumIsTheLastPlayers, "gx-front::lower::players::word"),
    (M::WordCountsAnyPlayerOfIt, "gx-front::lower::players::word"),
    (
        M::KeptDeadSeatPoisonsMask,
        "gx-compile::routine::players::kept",
    ),
    (M::TokensForAllButYou, "gx-front::lower::ability::unions"),
    (
        M::HandsCountedAfterTheDiscards,
        "gx-front::lower::players::took",
    ),
    (M::TheFirstNumberAlone, "gx-front::lower::filter"),
    (M::DamageDealtByUnread, "gx-front::lower::dmgtrig"),
    (M::StickerOnACardIsHeard, "gx-front::lower::sticker"),
    (M::DamageSourceAnyZone, "gx-front::lower::dmgtrig"),
    (M::DrawnThisWayByAnyone, "gx-compile::routine::arith"),
    (M::SpeedIsAlwaysOne, "gx-compile::routine::arith"),
    (M::SeatsDamagedInTurn, "gx-compile::routine::players"),
    (M::UnlessPaidAtPick, "gx-compile::routine::players"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AffectedRereadLive => "affected-reread-live",
        M::PerPlayerReadsAllPlayers => "per-player-reads-all-players",
        M::PerPlayerPutUnderCaster => "per-player-put-under-caster",
        M::PerPlayerAsksEveryone => "per-player-asks-everyone",
        M::PerPlayerDiscardsInTurn => "per-player-discards-in-turn",
        M::PerPlayerKindsReadLate => "per-player-kinds-read-late",
        M::AskedPlayersCountAsTakers => "asked-players-count-as-takers",
        M::EachVoteIsForTheFirstWord => "each-vote-is-for-the-first-word",
        M::ATiedVoteDoesNothing => "a-tied-vote-does-nothing",
        M::ObjectVotesNotCounted => "object-votes-not-counted",
        M::ObjectVoteTieIsBroken => "object-vote-tie-is-broken",
        M::TiedColoursLoseTheVote => "tied-colours-lose-the-vote",
        M::CountsAPlayerWhoDeclined => "counts-a-player-who-declined",
        M::StopsAskingAfterAPlayerPaid => "stops-asking-after-a-player-paid",
        M::PaysBeforeTheNextIsAsked => "pays-before-the-next-is-asked",
        M::OfferAskedOfWhoCannot => "offer-asked-of-who-cannot",
        M::OfferTakenInTurn => "offer-taken-in-turn",
        M::OfferPaidInPart => "offer-paid-in-part",
        M::OfferOfNothingAsked => "offer-of-nothing-asked",
        M::SomePlayerIsTheLastOne => "some-player-is-the-last-one",
        M::KeptPlayersAreAll => "kept-players-are-all",
        M::WordSumIsTheLastPlayers => "word-sum-is-the-last-players",
        M::WordCountsAnyPlayerOfIt => "word-counts-any-player-of-it",
        M::KeptDeadSeatPoisonsMask => "kept-dead-seat-poisons-mask",
        M::TokensForAllButYou => "tokens-for-all-but-you",
        M::HandsCountedAfterTheDiscards => "counts-the-hands-after-the-discards",
        M::TheFirstNumberAlone => "takes-the-first-number-alone",
        M::DamageDealtByUnread => "damage-dealt-by-unread",
        M::StickerOnACardIsHeard => "sticker-on-a-card-is-heard",
        M::DamageSourceAnyZone => "damage-source-any-zone",
        M::DrawnThisWayByAnyone => "drawn-this-way-by-anyone",
        M::SpeedIsAlwaysOne => "speed-is-always-one",
        M::SeatsDamagedInTurn => "seats-damaged-in-turn",
        M::UnlessPaidAtPick => "unless-paid-at-pick",
    }
}
