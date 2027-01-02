// group: EarlierReads + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::earlier_reads`: the wrong engines of a later
//! instruction that reads what an earlier one moved (CR 608.2c, 608.2h). Each is a wrong
//! lowering behind `toggle::on("name")` ([`toggle`] names it); debug builds only.

group! {
    EarlierReads;
    /// "Returned to your hand this way" counts every returned permanent (wrong,
    /// CR 108.3).
    YoursReadsAll,
    /// "Dies this way" holds of a destroyed permanent that was exiled instead (wrong,
    /// CR 700.4).
    DiedAnywhere,
    /// "If an artifact was destroyed this way" and "among them" test nothing (wrong,
    /// CR 608.2c).
    FilterIgnored,
    /// "This way" holds though the instruction moved nothing (wrong,
    /// CR 608.2c).
    AssumedDone,
    /// A characteristic of the moved card is read of the ability's source (wrong,
    /// CR 608.2h).
    SourceRead,
    /// "Returned to your hand this way" holds of a card put into the command zone instead
    /// (wrong, CR 614.6, 903.9b).
    TargetAsked,
    /// Of the permissions one effect gives only the first is given (wrong, CR 611.2a).
    OnePermissionOfSeveral,
    /// The cards a player or chance chose to move are not known after it (wrong, CR 608.2c).
    ChosenMoveForgotten,
    /// The card a player picked may be played this turn alone, not for as long as it is exiled (wrong, CR 611.2a).
    PickedPermissionThisTurn,
    /// Of the cards exiled this way that pass a test, each may be played (wrong, CR 608.2c).
    AmongExiledIsEach,
    /// For each player, the cards of every player are offered (wrong, CR 108.3).
    LoopOffersEveryPlayersCards,
    /// A process that is repeated is done once (wrong, CR 608.2).
    ProcessDoneOnce,
    /// A process that is repeated once goes on for as long as its test holds (wrong, CR 608.2).
    ProcessUncounted,
    /// "Another" and "all other" cards take in what an earlier instruction moved (wrong, CR 608.2h).
    BesideIgnored,
    /// Two kindred objects have a permanent type in common (wrong, CR 110.4).
    KindredIsAPermanentType,
    /// "Another" card than the permanent you sacrificed is none that anybody sacrificed (wrong, CR 608.2h).
    AnotherIsNoSacrifice,
    /// The source of a countered ability loses its abilities whatever kind of object it is (wrong, CR 608.2c).
    CounteredSourceAnyKind,
    /// "If they do" holds of a permanent its owner did not put on top of their library (wrong, CR 608.2c).
    PutOnTopAssumed,
    /// A permanent that went to another zone instead is not found there by the next sentence (wrong, CR 400.7j).
    ReplacedMoveLost,
    /// A card moved to a graveyard or exile is tested as the permanent before the move (wrong, CR 109.2, 608.2c, 614.6).
    MovedAfterCardTestedAsPermanent,
    /// Copying an exiled card to cast the copy casts the exiled card itself instead (wrong, CR 707.12).
    CopyExiledCardCastsOriginal,
    /// The owner of a bound card reads as the controller (wrong, CR 108.3).
    BoundOwnerIsController,
    /// The cards a loop binds become the source itself, which is not in exile (wrong, CR 608.2c).
    BoundPermissionIsSource,
    /// "Until the end of their next turn" never ends (wrong, CR 611.2a).
    OwnerNextTurnNeverEnds,
    /// "For as long as it remains exiled" ends at end of turn (wrong, CR 611.2b).
    WhileExiledEndsWithTurn,
    /// A joined "entered or was cast from exile" keeps only the cast alternative (wrong, CR 603.2c).
    JoinKeepsCastFromOnly,
    /// What is done "for each" of none is done once (wrong, CR 608.2h).
    DoneForEachOfNone,
    /// "A creature card from among them" is any card among them (wrong, CR 707.2, 400.7).
    AmongThemAnyCard,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::YoursReadsAll => "earlier-yours-reads-all",
        M::DiedAnywhere => "earlier-died-anywhere",
        M::FilterIgnored => "earlier-filter-ignored",
        M::AssumedDone => "earlier-assumed-done",
        M::SourceRead => "earlier-source-read",
        M::TargetAsked => "returned-this-way-anywhere",
        M::OnePermissionOfSeveral => "earlier-one-permission-of-several",
        M::ChosenMoveForgotten => "earlier-chosen-move-forgotten",
        M::PickedPermissionThisTurn => "picked-permission-this-turn",
        M::AmongExiledIsEach => "among-exiled-is-each",
        M::LoopOffersEveryPlayersCards => "loop-offers-every-players-cards",
        M::ProcessDoneOnce => "repeat-process-once",
        M::ProcessUncounted => "repeat-process-uncounted",
        M::BesideIgnored => "earlier-beside-ignored",
        M::KindredIsAPermanentType => "kindred-is-a-permanent-type",
        M::AnotherIsNoSacrifice => "another-is-no-sacrifice",
        M::CounteredSourceAnyKind => "countered-source-of-any-kind",
        M::PutOnTopAssumed => "earlier-put-on-top-assumed",
        M::ReplacedMoveLost => "earlier-replaced-move-lost",
        M::MovedAfterCardTestedAsPermanent => "moved-after-card-tested-as-permanent",
        M::CopyExiledCardCastsOriginal => "copy-exiled-card-casts-original",
        M::BoundOwnerIsController => "bound-owner-is-controller",
        M::BoundPermissionIsSource => "bound-card-permission-is-source",
        M::OwnerNextTurnNeverEnds => "owner-next-turn-never-ends",
        M::WhileExiledEndsWithTurn => "while-exiled-ends-with-turn",
        M::JoinKeepsCastFromOnly => "anyof-join-keeps-cast-from-only",
        M::DoneForEachOfNone => "repeated-at-least-once",
        M::AmongThemAnyCard => "among-them-any-card",
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AmongThemAnyCard,
        &["707.2"],
        &["a-real-planeswalker-does-not-offer-the-land-that-was-a-creature"],
    ),
    (
        M::DoneForEachOfNone,
        &["608.2h"],
        &["a-real-creature-cast-with-no-red-mana-gains-no-keyword"],
    ),
    (
        M::PutOnTopAssumed,
        &["608.2d"],
        &["a-real-permanent-its-owner-keeps-off-the-top-goes-to-the-bottom"],
    ),
    (
        M::PutOnTopAssumed,
        &["903.9b"],
        &["a-real-commander-that-goes-to-the-command-zone-was-not-put-on-top"],
    ),
    (
        M::ReplacedMoveLost,
        &["400.7j"],
        &["a-real-permanent-exiled-in-place-of-the-top-of-a-library-goes-to-the-bottom"],
    ),
    (
        M::BesideIgnored,
        &["608.2h"],
        &["a-real-sorcery-returns-another-permanent-card-than-the-one-its-player-sacrificed"],
    ),
    (
        M::AnotherIsNoSacrifice,
        &["608.2h"],
        &["a-real-sorcery-returns-another-permanent-card-than-the-one-its-player-sacrificed"],
    ),
    (
        M::CounteredSourceAnyKind,
        &["113.7"],
        &["a-real-creature-that-counters-a-lands-ability-takes-none-from-the-land"],
    ),
    (
        M::YoursReadsAll,
        &["608.2h"],
        &["a-real-draw-counts-only-the-cards-returned-to-your-hand"],
    ),
    (
        M::DiedAnywhere,
        &["608.2h"],
        &["a-real-destroy-that-exiles-instead-makes-no-token"],
    ),
    (
        M::FilterIgnored,
        &["608.2h"],
        &["a-real-destroy-draws-only-for-a-permanent-you-controlled-or-a-token"],
    ),
    (
        M::AssumedDone,
        &["608.2h"],
        &["a-real-return-to-hand-puts-a-counter-only-if-a-permanent-went"],
    ),
    (
        M::SourceRead,
        &["608.2h"],
        &["a-real-attacker-grows-by-the-power-and-toughness-of-the-creature-card-it-exiled"],
    ),
    (
        M::SourceRead,
        &["608.2h"],
        &["a-real-dying-creature-costs-life-for-the-mana-value-of-the-card-it-exiled"],
    ),
    (
        M::SourceRead,
        &["603.6c", "608.2h"],
        &["a-real-devil-pays-life-equal-to-mana-value-to-take-a-creature-from-an-opponents-graveyard"],
    ),
    (
        M::TargetAsked,
        &["903.9b"],
        &[
            "a-real-commander-that-goes-to-the-command-zone-instead-was-not-returned-to-hand",
            "a-real-commander-that-goes-to-the-command-zone-instead-deals-no-damage-by-its-power",
        ],
    ),
    (
        M::OnePermissionOfSeveral,
        &["611.1"],
        &["a-real-effect-of-two-permissions-gives-land-plays-and-free-casts"],
    ),
    (
        M::PickedPermissionThisTurn,
        &["611.1"],
        &["a-real-card-picked-from-the-exiled-graveyards-may-be-cast-as-long-as-it-is-exiled"],
    ),
    (
        M::AmongExiledIsEach,
        &["611.1"],
        &[
            "a-real-enchantment-lets-the-cards-worth-less-than-your-own-be-played-free",
            "a-real-enchantment-that-exiles-a-land-of-yours-lets-no-other-card-be-played",
            "a-real-enchantment-whose-player-has-no-card-to-exile-lets-no-card-be-played",
            "a-real-enchantment-counts-an-x-as-nothing-and-leaves-out-a-card-worth-as-much",
        ],
    ),
    (
        M::LoopOffersEveryPlayersCards,
        &["611.1"],
        &["a-real-land-card-of-each-opponent-may-be-played-as-long-as-it-is-exiled"],
    ),
    (
        M::ChosenMoveForgotten,
        &["611.1"],
        &["a-real-card-of-a-graveyard-exiled-at-random-is-played-this-turn"],
    ),
    (
        M::ProcessDoneOnce,
        &["608.2h"],
        &[
            "a-real-upkeep-reveal-is-repeated-until-a-card-is-no-land",
            "a-real-opponent-may-have-a-draw-spell-done-again",
            "a-real-clash-that-is-won-does-the-whole-spell-again",
            "a-real-die-that-comes-up-high-is-rolled-again",
            "a-real-reveal-repeated-by-choice-costs-the-life-of-each-card-alone",
            "a-real-trade-done-again-stops-when-nothing-is-left-to-sacrifice",
            "a-real-repeatable-flicker-exiles-and-returns-under-owners-control-across-passes",
        ],
    ),
    (
        M::ProcessUncounted,
        &["608.2h"],
        &[
            "a-real-punisher-is-done-twice-and-no-more",
            "a-real-draw-is-done-once-again-with-eight-lands",
            "a-real-repeatable-flicker-exiles-and-returns-under-owners-control-across-passes",
        ],
    ),
    (
        M::BesideIgnored,
        &["608.2h"],
        &[
            "a-real-mass-return-leaves-out-the-creatures-just-sacrificed",
            "a-real-return-of-another-card-is-not-offered-the-sacrificed-one",
            "a-real-return-of-all-other-cards-leaves-out-the-one-sacrificed",
        ],
    ),
    (
        M::FilterIgnored,
        &["608.2h"],
        &["a-real-draw-counts-the-opponents-who-control-a-returned-permanent"],
    ),
    (
        M::KindredIsAPermanentType,
        &["110.4"],
        &[
            "a-real-artifact-returns-only-a-permanent-of-a-permanent-type-of-the-one-that-came",
            "a-real-sorcery-exchanges-only-permanents-with-a-permanent-type-in-common",
        ],
    ),
    (
        M::MovedAfterCardTestedAsPermanent,
        &["614.6", "701.8a"],
        &[
            "a-real-destroy-and-return-does-not-return-a-creature-exiled-instead",
            "a-real-destroy-and-return-does-not-return-an-animated-land-from-graveyard",
        ],
    ),
    (
        M::CopyExiledCardCastsOriginal,
        &["707.12"],
        &[
            "a-real-imprint-artifact-copies-exiled-instant-and-casts-free",
            "a-real-imprint-upkeep-artifact-copies-split-card-and-casts-one-half",
            "a-real-imprint-equipment-copies-exiled-instant-on-combat-damage",
        ],
    ),
    (
        M::BoundOwnerIsController,
        &["611.1"],
        &["a-real-instant-exiles-a-target-and-the-top-for-each-owner-to-play"],
    ),
    (
        M::BoundPermissionIsSource,
        &["611.1"],
        &["a-real-instant-exiles-a-target-and-the-top-for-each-owner-to-play"],
    ),
    (
        M::OwnerNextTurnNeverEnds,
        &["611.1"],
        &["a-real-instant-exiles-a-target-and-the-top-for-each-owner-to-play"],
    ),
    (
        M::WhileExiledEndsWithTurn,
        &["611.1"],
        &["a-real-enchantment-exiles-creatures-and-lets-owners-play-them-while-exiled"],
    ),
    (
        M::JoinKeepsCastFromOnly,
        &["611.1"],
        &["a-real-enchantment-exiles-creatures-and-lets-owners-play-them-while-exiled"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DoneForEachOfNone, "gx-front::lower::effects"),
    (M::YoursReadsAll, "gx-front::lower::results"),
    (M::DiedAnywhere, "gx-front::lower::result_set"),
    (M::FilterIgnored, "gx-front::lower::results"),
    (M::AssumedDone, "gx-front::lower::found_read"),
    (M::SourceRead, "gx-front::lower::results"),
    (M::TargetAsked, "gx-front::lower::misread"),
    (M::AmongThemAnyCard, "gx-front::lower::misread"),
    (M::OnePermissionOfSeveral, "gx-front::lower::player_rule::named"),
    (M::ChosenMoveForgotten, "gx-front::lower::lanes::pick_set"),
    (M::PickedPermissionThisTurn, "gx-front::lower::player_rule::named"),
    (M::AmongExiledIsEach, "gx-front::lower::player_rule::named"),
    (M::LoopOffersEveryPlayersCards, "gx-compile::routine::mill_this_way"),
    (M::ProcessDoneOnce, "gx-compile::routine::repeat"),
    (M::ProcessUncounted, "gx-compile::routine::repeat"),
    (M::BesideIgnored, "gx-front::lower::filter"),
    (M::KindredIsAPermanentType, "gx-front::lower::shares"),
    (M::AnotherIsNoSacrifice, "gx-front::lower::results"),
    (M::CounteredSourceAnyKind, "gx-front::lower::result_set::kept"),
    (M::PutOnTopAssumed, "gx-front::lower::lanes::m1_thisway"),
    (M::ReplacedMoveLost, "gx-front::lower::lanes::m1_thisway"),
    (M::MovedAfterCardTestedAsPermanent, "gx-front::lower::result_set"),
    (M::CopyExiledCardCastsOriginal, "gx-front::lower::play"),
    (M::BoundOwnerIsController, "gx-front::lower::player_rule::named"),
    (M::BoundPermissionIsSource, "gx-front::lower::player_rule::named"),
    (M::OwnerNextTurnNeverEnds, "gx-front::lower::player_rule::named"),
    (M::WhileExiledEndsWithTurn, "gx-front::lower::player_rule::named"),
    (M::JoinKeepsCastFromOnly, "gx-front::lower::anyof"),
];
