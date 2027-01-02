// group: EngWatchRecords + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::eng_watch_records`: the engine points of the watched
//! filters that count what happened this turn (`gx_prog::spell::tally::edge`), one-line wrong
//! branches behind `gx_state::mutant::on("name")` in `gx-core::act::tally` and in the readers of
//! those counts. Compiled in a debug build only.

group! {
    EngWatchRecords;
    /// A watch of casts counts every spell its caster casts, whatever the filter says
    /// (CR 601.2i).
    CastWatchCountsAnySpell,
    /// A watch of casts counts no spell (CR 601.2i).
    CastWatchCountsNothing,
    /// What an opponent who left did this turn is not found (CR 800.4i).
    WatchForgetsAPlayerWhoLeft,
    /// A cost change of the nth spell of a turn changes every spell of the kind (CR 601.2f).
    NthSpellCostChangesEverySpell,
    /// A watch of a card or a permanent that moved counts none (CR 701.9a).
    MoveWatchCountsNothing,
    /// A watch of a card or a permanent that moved counts it for the active player.
    MoveWatchCountsForTheActivePlayer,
    /// A watch of sacrifices counts for the permanent's owner, not its controller (CR 701.21a).
    SacrificeWatchReadsOwner,
    /// A watch of cards put into a graveyard counts only those from the battlefield (CR 404.1).
    GraveyardWatchReadsDeathsOnly,
    /// A watch of cards put into a graveyard counts a token (CR 111.7).
    GraveyardWatchCountsTokens,
    /// A watch of the permanents that left the battlefield counts one of any kind (CR 608.2h).
    LeftWatchCountsAnyPermanent,
    /// No spell counts as cast for its warp cost (CR 702.185a).
    CastWatchMissesWarp,
    /// Every spell a watch counts was cast from a hand (CR 601.2a).
    CastWatchZoneIsHand,
    /// A phased-out permanent that leaves the game with its owner left the battlefield
    /// (CR 702.26k).
    PhasedOutLeaverCounted,
    /// "Each spell other than your first" hears the second spell alone (CR 603.2).
    LaterSpellIsNoNth,
    /// A watch of damage dealt to a player counts it whatever dealt it (CR 608.2h).
    DamageWatchCountsAnySource,
    /// "Another creature entered this turn" is met by the source's own entry (CR 400.7).
    AnotherCountsItself,
    /// A watch of objects put from one zone into another counts them from any zone (CR 400.7).
    MovedWatchForgetsTheZoneItLeft,
    /// A watch of objects put into their owner's hand or graveyard counts them for the player who
    /// controlled them (CR 400.3).
    MovedWatchReadsController,
    /// A watch of a surveil is met by a scry (CR 701.22d, 701.25d).
    ScryWatchCountsASurveil,
    /// A counter put on a card in exile or a graveyard counts as put on a creature (CR 109.2).
    CounterWatchAnyZone,
    /// The greatest mana value among the spells cast is their total (CR 202.3).
    GreatestCastIsTheTotal,
    /// A spell of two card types counts by one of them (CR 205.2a).
    CastTypesFirstAlone,
    /// A permanent put into exile counts for its owner and not for who controlled it (wrong lowering, CR 608.2h).
    ExiledCountsForItsOwner,
    /// A card discarded for anything counts as cycled (wrong lowering, CR 702.29a).
    CycledReadsDiscards,
    /// The damage dealt to the source is that of one player's sources (wrong compile, CR 120.3).
    OwnDamageOfOnePlayer,
    /// A payment of energy counts once, however much it was (CR 107.14).
    EnergyLostCountsOnce,
    /// Only a spell cast from exile was played from there (wrong lowering, CR 701.18a).
    PlayedFromExileIsCast,
    /// A ward that costs life equal to a power asks for nothing (CR 702.21a).
    WardOfPowerCostsNothing,
    /// Every land a watch counts was played from a hand (CR 305.4).
    LandPlayedZoneIsHand,
    /// A permanent its own controller's spell or ability destroyed counts as an opponent's doing (CR 701.8a).
    DestroyedByAnyone,
    /// "This combat" reads any combat of the turn (CR 506.1).
    ThisCombatIsThisTurn,
    /// Who blocked and who was blocked are taken for each other (CR 509.1g).
    BlockedPairReversed,
    /// A delayed trigger forgets what a creature that is gone blocked (CR 608.2i).
    GoneBlockerIsForgotten,
    /// "Blocked or was blocked" asks only the first (wrong lowering, CR 509.1h).
    BlockedOrWasBlockedReadsOne,
    /// Every attacker counts as having enlisted a creature this combat (CR 702.154c).
    EnlistedThisCombatIsAnyAttacker,
    /// Enlist history for this combat is never read (CR 702.154c).
    EnlistedThisCombatUnread,
    /// Cards put into a graveyard outside combat are marked as put there this combat (CR 506.1).
    PutInYardOutsideCombat,
    /// "Put into a graveyard this combat" is never read (CR 506.1).
    PutInYardThisCombatUnread,
}

/// The toggle name a wrong lowering turns on, `None` for an engine point.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExiledCountsForItsOwner => Some("exiled-permanent-counts-for-its-owner"),
        M::CycledReadsDiscards => Some("cycled-this-turn-reads-discards"),
        M::BlockedOrWasBlockedReadsOne => Some("blocked-or-was-blocked-reads-one"),
        M::PlayedFromExileIsCast => Some("played-from-exile-is-cast"),
        M::OwnDamageOfOnePlayer => Some("own-damage-of-one-player"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EnergyLostCountsOnce, "energy-lost-counts-once"),
    (M::LandPlayedZoneIsHand, "land-played-zone-is-hand"),
    (M::DestroyedByAnyone, "destroyed-by-anyone"),
    (M::ThisCombatIsThisTurn, "this-combat-is-this-turn"),
    (M::EnlistedThisCombatIsAnyAttacker, "enlisted-this-combat-is-any-attacker"),
    (M::EnlistedThisCombatUnread, "enlisted-this-combat-unread"),
    (M::PutInYardOutsideCombat, "put-in-yard-outside-combat"),
    (M::PutInYardThisCombatUnread, "put-in-yard-this-combat-unread"),
    (M::BlockedPairReversed, "blocked-pair-reversed"),
    (M::GoneBlockerIsForgotten, "gone-blocker-is-forgotten"),
    (M::WardOfPowerCostsNothing, "ward-of-power-costs-nothing"),
    (M::CastWatchCountsAnySpell, "cast-watch-counts-any-spell"),
    (M::CastWatchCountsNothing, "cast-watch-counts-nothing"),
    (M::WatchForgetsAPlayerWhoLeft, "watch-forgets-a-player-who-left"),
    (M::NthSpellCostChangesEverySpell, "nth-spell-cost-changes-every-spell"),
    (M::MoveWatchCountsNothing, "move-watch-counts-nothing"),
    (M::MoveWatchCountsForTheActivePlayer, "move-watch-counts-for-the-active-player"),
    (M::SacrificeWatchReadsOwner, "sacrifice-watch-reads-owner"),
    (M::GraveyardWatchReadsDeathsOnly, "graveyard-watch-reads-deaths-only"),
    (M::GraveyardWatchCountsTokens, "graveyard-watch-counts-tokens"),
    (M::LeftWatchCountsAnyPermanent, "left-watch-counts-any-permanent"),
    (M::CastWatchMissesWarp, "cast-watch-misses-warp"),
    (M::CastWatchZoneIsHand, "cast-watch-zone-is-hand"),
    (M::PhasedOutLeaverCounted, "phased-out-leaver-counted"),
    (M::LaterSpellIsNoNth, "later-spell-is-no-nth"),
    (M::DamageWatchCountsAnySource, "damage-watch-counts-any-source"),
    (M::AnotherCountsItself, "another-counts-itself"),
    (M::MovedWatchForgetsTheZoneItLeft, "moved-watch-forgets-the-zone-it-left"),
    (M::MovedWatchReadsController, "moved-watch-reads-controller"),
    (M::ScryWatchCountsASurveil, "scry-watch-counts-a-surveil"),
    (M::CounterWatchAnyZone, "counter-watch-any-zone"),
    (M::GreatestCastIsTheTotal, "greatest-cast-is-the-total"),
    (M::CastTypesFirstAlone, "cast-types-first-alone"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ThisCombatIsThisTurn,
        &["506.1"],
        &[
            "a-real-creature-that-attacked-this-combat-lends-its-wolf-a-blocker",
            "a-real-creature-that-blocked-this-combat-is-marked-at-its-end-though-it-left-combat",
            "a-real-creature-that-dies-hits-only-what-it-blocked-in-this-combat",
            "a-real-spell-lets-only-what-its-target-blocked-this-combat-trample",
            "a-real-enlist-soldier-gives-double-strike-and-draws-in-its-first-combat-only",
            "a-real-lich-returns-a-creature-from-main-not-one-put-into-graveyard-this-combat",
        ],
    ),
    (
        M::EnlistedThisCombatIsAnyAttacker,
        &["702.154c"],
        &["a-real-enlist-soldier-gives-double-strike-and-draws-in-its-first-combat-only"],
    ),
    (
        M::EnlistedThisCombatUnread,
        &["702.154c"],
        &[
            "a-real-enlist-soldier-gives-double-strike-and-draws-in-its-first-combat-only",
            "a-real-enlist-soldier-still-gives-double-strike-after-enlisted-creature-dies",
            "a-real-enlist-soldier-draws-when-pumped-attacker-dies-before-resolution",
            "a-real-enlist-soldier-below-power-four-gains-double-strike-without-drawing",
        ],
    ),
    (
        M::PutInYardOutsideCombat,
        &["506.1"],
        &["a-real-lich-returns-a-creature-from-main-not-one-put-into-graveyard-this-combat"],
    ),
    (
        M::PutInYardThisCombatUnread,
        &["506.1"],
        &[
            "a-real-lich-returns-a-creature-from-main-not-one-put-into-graveyard-this-combat",
            "a-real-lich-that-dies-in-combat-triggers-for-planeswalker-and-skips-itself-and-discards",
            "a-real-lich-ignores-a-reanimated-creature-that-died-again-this-combat",
        ],
    ),
    (
        M::BlockedPairReversed,
        &["509.1g"],
        &[
            "a-real-spell-destroys-what-its-wall-blocked-in-two-combats",
            "a-real-creature-that-blocks-takes-what-it-blocked-with-it-at-end-of-combat",
        ],
    ),
    (
        M::GoneBlockerIsForgotten,
        &["608.2i"],
        &["a-real-spell-destroys-what-its-wall-blocked-in-two-combats"],
    ),
    (
        M::BlockedOrWasBlockedReadsOne,
        &["509.1h"],
        &[
            "a-real-enchantment-destroys-all-that-blocked-or-were-blocked-this-turn",
            "a-real-spell-destroys-both-the-blockers-and-the-blocked-of-its-target",
        ],
    ),
    (
        M::LandPlayedZoneIsHand,
        &["305.4"],
        &["a-real-creature-deals-damage-if-a-land-or-spell-was-played-from-elsewhere-than-the-hand"],
    ),
    (
        M::DestroyedByAnyone,
        &["701.8b"],
        &[
            "a-trap-costs-less-once-an-opponent-destroyed-a-noncreature-permanent-of-its-caster",
            "a-trap-costs-less-once-the-ability-of-an-opponents-sacrificed-creature-destroyed-an-artifact",
        ],
    ),
    (
        M::EnergyLostCountsOnce,
        &["107.14"],
        &["a-real-artifact-draws-once-four-energy-were-paid-this-turn"],
    ),
    (
        M::PlayedFromExileIsCast,
        &["701.18a"],
        &["a-real-enchantment-makes-a-token-unless-a-card-was-played-from-exile"],
    ),
    (
        M::WardOfPowerCostsNothing,
        &["702.21a"],
        &["a-real-ward-costs-life-equal-to-the-power-its-permanent-has-as-it-resolves"],
    ),
    (
        M::ExiledCountsForItsOwner,
        &["608.2h"],
        &["a-real-creature-makes-a-token-for-each-creature-exiled-under-an-opponents-control"],
    ),
    (
        M::CycledReadsDiscards,
        &["702.29c"],
        &["a-real-card-returns-from-the-graveyard-after-two-cards-were-cycled"],
    ),
    (
        M::OwnDamageOfOnePlayer,
        &["120.3"],
        &[
            "a-real-creature-that-dies-draws-if-four-damage-was-dealt-to-it-by-two-players",
            "a-real-creature-that-dies-deals-three-damage-if-four-were-dealt-to-it",
        ],
    ),
    (
        M::MovedWatchForgetsTheZoneItLeft,
        &["701.17a", "404.1"],
        &[
            "a-real-spell-draws-for-each-card-milled-this-turn",
            "a-real-creature-counts-the-nontoken-creatures-put-into-your-graveyard",
        ],
    ),
    (
        M::MovedWatchReadsController,
        &["404.1"],
        &["a-real-creature-counts-the-nontoken-creatures-put-into-your-graveyard"],
    ),
    (
        M::CounterWatchAnyZone,
        &["122.6"],
        &["a-real-counter-on-a-card-in-exile-is-not-on-a-creature"],
    ),
    (
        M::GreatestCastIsTheTotal,
        &["107.3"],
        &["a-real-creature-makes-a-token-of-the-greatest-mana-value-cast"],
    ),
    (
        M::CastTypesFirstAlone,
        &["205.2a"],
        &["a-real-creature-draws-for-each-card-type-among-the-spells-cast"],
    ),
    (
        M::ScryWatchCountsASurveil,
        &["701.25d"],
        &["a-real-creature-surveils-and-has-deathtouch-until-the-turn-ends"],
    ),
    (
        M::CastWatchCountsAnySpell,
        &["603.2h", "608.2h", "107.3", "611.3a"],
        &[
            "a-real-first-enchantment-spell-each-turn-is-counted-by-its-kind",
            "a-real-first-spell-with-x-in-its-cost-each-turn-is-counted-by-its-cost",
            "a-real-arrival-looks-only-if-an-opponent-cast-a-spell-of-the-colours",
            "a-real-attacker-does-not-count-a-cheaper-spell",
            "a-real-end-step-token-needs-no-creature-spell-of-that-player",
            "a-real-creature-is-not-blocked-the-turn-its-controller-cast-an-artifact",
        ],
    ),
    (
        M::AnotherCountsItself,
        &["400.7"],
        &[
            "a-real-creature-is-blocked-the-turn-only-it-entered-and-its-twin-is-not",
            "a-real-creature-does-not-grow-by-its-own-entry",
            "a-real-end-step-trigger-waits-for-another-creature",
        ],
    ),
    (
        M::DamageWatchCountsAnySource,
        &["608.2h"],
        &["a-real-prize-opens-only-after-a-legendary-creatures-combat-damage"],
    ),
    (
        M::CastWatchCountsNothing,
        &["603.2h", "608.2h", "601.2a"],
        &[
            "a-real-first-enchantment-spell-each-turn-is-counted-by-its-kind",
            "a-real-end-step-draw-is-lost-by-a-spell-cast-from-the-hand",
            "a-real-enchantment-spell-cast-before-the-watcher-arrived-is-the-first",
            "a-real-arrival-looks-after-an-opponents-spell-of-the-colours",
            "a-real-attacker-counts-its-own-cast-of-a-costly-spell",
            "a-real-end-step-token-needs-no-creature-spell-of-that-player",
            "a-real-search-needs-two-named-spells-cast-this-turn",
        ],
    ),
    (
        M::WatchForgetsAPlayerWhoLeft,
        &["800.4i"],
        &[
            "a-real-arrival-looks-after-a-player-who-cast-the-spell-left",
            "a-real-prize-opens-after-the-legendary-creature-and-the-player-it-hit-left",
            "a-real-spell-costs-less-after-the-opponent-who-cast-two-spells-left",
            "a-real-activation-looks-for-damage-to-an-opponent-who-left",
            "a-real-arrival-looks-for-life-lost-by-an-opponent-who-left",
            "a-real-bloodthirst-creature-looks-for-damage-to-an-opponent-who-left",
            "a-real-creature-enters-with-a-counter-for-an-opponent-who-lost-life-and-left",
            "a-real-end-step-finds-three-life-lost-by-an-opponent-who-left",
            "a-real-end-step-looks-for-life-lost-by-an-opponent-who-left",
            "a-real-grant-to-an-entering-creature-looks-for-an-opponent-who-left",
            "a-real-spell-may-be-cast-for-spectacle-after-the-opponent-who-lost-life-left",
        ],
    ),
    (
        M::NthSpellCostChangesEverySpell,
        &["601.2f"],
        &[
            "a-real-first-creature-spell-each-turn-costs-less-and-the-second-does-not",
            "a-real-first-flying-creature-spell-of-its-controllers-turn-costs-less",
            "a-real-first-flying-spell-is-used-up-without-generic-mana",
            "a-real-flying-spell-cast-before-the-source-is-the-first",
            "a-real-second-spell-each-turn-counts-the-one-cast-before-the-source",
        ],
    ),
    (
        M::MoveWatchCountsNothing,
        &["608.2h"],
        &[
            "a-real-end-step-counts-a-card-discarded-before-the-source-arrived",
            "a-real-draw-counts-the-cards-the-target-discarded-this-turn",
            "a-real-spell-costs-less-for-each-card-its-caster-cycled-or-discarded",
        ],
    ),
    (
        M::MoveWatchCountsForTheActivePlayer,
        &["608.2h"],
        &[
            "a-real-end-step-does-not-count-a-card-another-player-discarded",
            "a-real-draw-counts-the-cards-the-target-discarded-this-turn",
        ],
    ),
    (
        M::SacrificeWatchReadsOwner,
        &["608.2h"],
        &[
            "a-real-spell-costs-less-after-its-caster-sacrificed-a-borrowed-artifact",
        ],
    ),
    (
        M::GraveyardWatchReadsDeathsOnly,
        &["608.2h"],
        &[
            "a-real-spell-costs-less-after-its-caster-discarded-a-creature-card",
        ],
    ),
    (
        M::GraveyardWatchCountsTokens,
        &["608.2h"],
        &[
            "a-real-spell-costs-less-only-for-a-creature-card-in-its-casters-graveyard",
        ],
    ),
    (
        M::LeftWatchCountsAnyPermanent,
        &["608.2h"],
        &[
            "a-real-end-step-does-not-look-for-a-land-that-left",
        ],
    ),
    (
        M::CastWatchMissesWarp,
        &["702.185c"],
        &[
            "a-real-end-step-counts-a-warped-spell",
        ],
    ),
    (
        M::CastWatchZoneIsHand,
        &["601.2a"],
        &[
            "a-real-count-of-spells-asks-which-were-cast-from-the-casters-hand",
            "a-real-draw-counts-the-spells-cast-from-a-graveyard",
        ],
    ),
    (
        M::PhasedOutLeaverCounted,
        &["702.26k"],
        &[
            "a-real-spell-does-not-count-a-phased-out-permanent-that-left-with-its-owner",
            "a-real-revolt-spell-does-not-count-a-phased-out-permanent-that-left-with-its-owner",
        ],
    ),
    (
        M::LaterSpellIsNoNth,
        &["603.2h"],
        &[
            "a-real-trigger-hears-each-instant-after-an-opponents-first",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EnergyLostCountsOnce, "gx-core::act::tally::acts"),
    (M::LandPlayedZoneIsHand, "gx-core::act::tally::moved"),
    (M::DestroyedByAnyone, "gx-core::act::tally::moved"),
    (M::ThisCombatIsThisTurn, "gx-core::control::combat::history"),
    (M::EnlistedThisCombatIsAnyAttacker, "gx-core::control::combat::history"),
    (M::EnlistedThisCombatUnread, "gx-core::control::combat::history"),
    (M::PutInYardOutsideCombat, "gx-core::act::tally::arrived"),
    (M::PutInYardThisCombatUnread, "gx-core::control::combat::history"),
    (M::BlockedPairReversed, "gx-core::control::combat::history"),
    (M::GoneBlockerIsForgotten, "gx-core::trigger::held"),
    (M::BlockedOrWasBlockedReadsOne, "gx-front::lower::history::object"),
    (M::PlayedFromExileIsCast, "gx-front::lower::history"),
    (M::WardOfPowerCostsNothing, "gx-core::trigger::keyword"),
    (M::ExiledCountsForItsOwner, "gx-front::lower::history"),
    (M::CycledReadsDiscards, "gx-front::lower::history"),
    (M::OwnDamageOfOnePlayer, "gx-compile::routine::m1p_history"),
    (M::GreatestCastIsTheTotal, "gx-core::act::tally::cast"),
    (M::CastTypesFirstAlone, "gx-core::act::tally::cast"),
    (M::CastWatchCountsAnySpell, "gx-core::act::tally"),
    (M::CastWatchCountsNothing, "gx-core::act::tally"),
    (M::WatchForgetsAPlayerWhoLeft, "gx-core::exec::tally"),
    (M::NthSpellCostChangesEverySpell, "gx-core::control::cast::costmods"),
    (M::MoveWatchCountsNothing, "gx-core::act::tally::moved"),
    (M::MoveWatchCountsForTheActivePlayer, "gx-core::act::tally::moved"),
    (M::SacrificeWatchReadsOwner, "gx-core::act::tally::moved"),
    (M::GraveyardWatchReadsDeathsOnly, "gx-core::act::tally::moved"),
    (M::GraveyardWatchCountsTokens, "gx-core::act::tally::moved"),
    (M::LeftWatchCountsAnyPermanent, "gx-core::act::tally::moved"),
    (M::CastWatchMissesWarp, "gx-core::act::tally::cast"),
    (M::CastWatchZoneIsHand, "gx-core::act::tally::cast"),
    (M::PhasedOutLeaverCounted, "gx-core::act::tally"),
    (M::LaterSpellIsNoNth, "gx-core::trigger::cond::nth"),
    (M::DamageWatchCountsAnySource, "gx-core::act::tally::damage"),
    (M::AnotherCountsItself, "gx-core::act::tally::another"),
    (M::MovedWatchForgetsTheZoneItLeft, "gx-core::act::tally"),
    (M::MovedWatchReadsController, "gx-core::act::tally"),
    (M::ScryWatchCountsASurveil, "gx-core::act::tally"),
    (M::CounterWatchAnyZone, "gx-core::act::tally::acts"),
];
