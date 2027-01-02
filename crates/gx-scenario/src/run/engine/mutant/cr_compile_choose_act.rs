// group: CrCompileChooseAct + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_choose_act`: the wrong compile
//! of "a player chooses `n` permanents they control, then ..." (CR 608.2d,
//! 609.3), a `toggle::on("name")` branch in `gx-compile` ([`toggle`] names it).

group! {
    CrCompileChooseAct;
    /// The ability's controller makes the choice, whoever the text names as
    /// the chooser (wrong, CR 608.2d).
    ChooserIsController,
    /// The choice takes every candidate, not the `n` the text names (wrong,
    /// CR 609.3).
    ChooseActMovesAll,
    /// The permanents chosen are acted on with the rest (wrong, CR 608.2d).
    ChooseRestIncludesPicks,
    /// Only the controller chooses when each player should (wrong, CR 101.4).
    ChooseRestControllerOnly,
    /// Only the first kind gets a pick list; the others are left unpicked and
    /// sacrificed (wrong, CR 608.2d).
    ChooseKindsFirstOnly,
    /// The controller picks only among their own permanents, not each
    /// player's (wrong, CR 608.2d).
    ChooseKindsOwnOnly,
    /// The choices go round once per kind, not once per player (wrong, CR 101.4).
    ChooseKindsByKind,
    /// "The greatest mana value among" is not read: every creature the chooser
    /// controls is offered (wrong, CR 608.2d).
    ChooseActGreatestIgnored,
    /// The controller chooses at every opponent's turn, not the opponent (wrong,
    /// CR 608.2d, 101.4).
    ChooseEachControllerChooses,
    /// The controller chooses among the first opponent's permanents only
    /// (wrong, CR 608.2d).
    ChooseEachFirstOpponent,
    /// Each player searches, puts and shuffles, or pays or loses, before the next one chooses
    /// (wrong, CR 101.4).
    EachSearchInTurn,
    /// Each player's chosen cards move before the next player chooses (wrong,
    /// CR 101.4).
    EachChooseMoveInTurn,
    /// A card picked from a graveyard is chosen among the chooser's own
    /// graveyard only, not every graveyard the text names (wrong, CR 608.2d,
    /// 400.3).
    YardsOwnOnly,
    /// A card another player picked enters under the chooser, not under the
    /// ability's controller (wrong, CR 110.2a, 608.2c).
    YoursPutUnderChooser,
    /// A pick of permanents to untap offers untapped ones too, and a pick to
    /// tap offers tapped ones (wrong, CR 701.26b, 608.2d).
    ChooseActOffersAnyState,
    /// Cards picked one after the other and then moved together move one pick at
    /// a time (wrong, CR 603.2c, 608.2c).
    PickedTogetherMoveApart,
    /// A later pick offers a card an earlier pick of the same instruction took
    /// (wrong, CR 608.2c, 608.2d).
    PickedTogetherOfferedAgain,
    /// Of what each player picked in turn, only the last one's picks are acted on (wrong, CR 101.4,
    /// 608.2c).
    EachPickKeepsTheLast,
    /// Of what each player left unpicked in turn, only the last one's is acted on (wrong, CR 101.4,
    /// 608.2c).
    EachPickRestOfTheLast,
    /// A permanent chosen for one kind is not offered for the next one it is of (wrong, CR 608.2d).
    KindsChosenApart,
    /// A card chosen for one kind is offered again for the next one it is of (wrong, CR 608.2d).
    KindsOfCardsShared,
    /// Who gives up a permanent of each of two kinds may pick the only one of the second for the first
    /// (wrong, CR 609.3).
    KindsGivenUpMayBeOne,
    /// What is attached to the card just put onto the battlefield is attached to nothing (wrong, CR 701.3a).
    EquipmentLooseByThePut,
    /// The token copy of the exiled card is without the exceptions (wrong, CR 707.9b).
    ExiledCardCopiedPlainly,
    /// "The rest" is only of the objects of the kinds chosen among (wrong, CR 608.2c).
    RestOfTheKindsAlone,
    /// "The rest" is what each player had when asked, not what they have after every choice (wrong,
    /// CR 608.2h, 610.3c).
    EachPickRestBeforeTheChoices,
    /// The counter of a player who left goes on what they picked, which its owner has again and keeps (wrong,
    /// CR 608.2h, 800.4a).
    LeaversPickIsKept,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KindsChosenApart,
        &["609.1"],
        &["a-real-creature-that-enters-destroys-a-land-of-each-basic-land-type"],
    ),
    (
        M::KindsGivenUpMayBeOne,
        &["609.1"],
        &["a-real-player-gives-up-an-artifact-and-a-land-not-one-artifact-land-for-both"],
    ),
    (
        M::EquipmentLooseByThePut,
        &["609.1"],
        &["a-real-creature-put-from-the-hand-takes-the-equipment-of-the-dead-one"],
    ),
    (
        M::ExiledCardCopiedPlainly,
        &["707.9b"],
        &["a-real-copy-of-the-exiled-card-attacks-with-the-horse-and-is-gone-after-combat"],
    ),
    (
        M::KindsOfCardsShared,
        &["609.1"],
        &["a-real-card-revealed-is-chosen-for-one-keyword-only"],
    ),
    (
        M::RestOfTheKindsAlone,
        &["101.4"],
        &["a-real-player-chooses-one-land-for-two-basic-land-types-and-gives-up-the-rest"],
    ),
    (
        M::ChooserIsController,
        &["609.1"],
        &["a-real-edict-asks-the-targeted-seat-to-choose-its-own-creature"],
    ),
    (
        M::ChooseActMovesAll,
        &["609.1"],
        &["a-real-two-lands-return-as-one-pick-list-of-two"],
    ),
    (
        M::ChooseRestIncludesPicks,
        &["609.1", "101.4"],
        &[
            "a-real-up-to-one-choice-of-any-creature-spares-it-and-destroys-the-rest",
            "each-player-keeps-one-creature-and-the-rest-are-destroyed",
        ],
    ),
    (
        M::ChooseRestControllerOnly,
        &["101.4"],
        &["each-player-keeps-one-creature-and-the-rest-are-destroyed"],
    ),
    (
        M::ChooseKindsFirstOnly,
        &["101.4"],
        &[
            "each-player-keeps-one-of-each-kind-they-control-and-sacrifices-the-rest",
            "the-controller-picks-one-of-each-kind-for-every-player-and-the-rest-are-sacrificed",
        ],
    ),
    (
        M::ChooseKindsByKind,
        &["101.4"],
        &["each-player-chooses-in-turn-order-from-the-active-seat-not-the-first-seat"],
    ),
    (
        M::ChooseKindsOwnOnly,
        &["101.4"],
        &["the-controller-picks-one-of-each-kind-for-every-player-and-the-rest-are-sacrificed"],
    ),
    (
        M::ChooseActGreatestIgnored,
        &["609.1"],
        &[
            "a-real-edict-for-the-greatest-value-makes-the-target-choose-among-the-tied",
            "a-real-edict-for-the-greatest-value-offers-only-the-one-that-is-greatest",
        ],
    ),
    (
        M::ChooseEachControllerChooses,
        &["609.1"],
        &["a-real-chapter-has-each-opponent-choose-their-own-greatest-value-and-return-them-together"],
    ),
    (
        M::ChooseEachFirstOpponent,
        &["609.1"],
        &["a-real-arrival-trigger-has-the-controller-choose-each-opponents-greatest-power"],
    ),
    (
        M::EachSearchInTurn,
        &["101.4"],
        &[
            "a-real-creature-lets-each-other-player-draw-as-one-casts-a-noncreature-spell",
            "a-real-each-player-search-chooses-in-turn-order-then-all-put-together",
            "an-instant-asks-every-player-before-the-first-hand-is-discarded",
            "a-permanent-lost-for-not-paying-mana-waits-for-the-next-opponents-choice",
            "every-hand-is-discarded-before-the-first-player-draws",
            "a-real-number-reads-a-commander-on-the-battlefield-or-in-the-command-zone",
        ],
    ),
    (
        M::EachChooseMoveInTurn,
        &["101.4"],
        &[
            "a-real-each-opponent-exiles-a-card-chooses-in-turn-order-then-all-exile-together",
            "a-real-each-player-puts-a-graveyard-creature-onto-the-battlefield-after-all-have-chosen",
            "a-real-each-player-may-put-a-card-from-their-hand-onto-the-battlefield-all-at-once",
        ],
    ),
    (
        M::YardsOwnOnly,
        &["110.2a"],
        &["a-real-you-put-a-creature-card-from-any-graveyard-onto-the-battlefield"],
    ),
    (
        M::YoursPutUnderChooser,
        &["110.2a"],
        &[
            "a-real-target-opponent-picks-an-artifact-card-of-their-graveyard-and-you-get-it",
            "a-real-each-opponent-picks-a-creature-card-and-you-get-all-of-them",
        ],
    ),
    (
        M::ChooseActOffersAnyState,
        &["701.26b"],
        &[
            "a-real-untap-one-at-an-opponents-upkeep-offers-only-tapped-creatures",
            "a-real-untap-one-at-an-opponents-upkeep-with-nothing-tapped-asks-nothing",
        ],
    ),
    (
        M::PickedTogetherMoveApart,
        &["700.1"],
        &[
            "a-real-return-of-two-cards-picked-apart-is-one-event-for-a-graveyard-watcher",
            "a-real-return-of-a-creature-and-a-land-card-is-one-event-for-a-graveyard-watcher",
        ],
    ),
    (
        M::PickedTogetherOfferedAgain,
        &["608.2d"],
        &["a-real-card-of-two-types-picked-first-is-not-offered-for-the-second-pick"],
    ),
    (
        M::EachPickKeepsTheLast,
        &["101.4"],
        &[
            "everything-each-player-chose-is-destroyed-at-one-time",
            "every-creature-a-player-chose-in-the-last-chapter-is-destroyed",
            "the-caster-gains-the-creature-each-opponent-chose",
            "one-of-the-permanents-chosen-for-each-opponent-is-destroyed",
        ],
    ),
    (
        M::EachPickRestOfTheLast,
        &["101.4", "701.21a"],
        &[
            "each-player-keeps-creatures-within-a-total-power-and-sacrifices-the-rest",
            "each-opponent-keeps-two-graveyard-cards-and-exiles-the-rest",
        ],
    ),
    (
        M::LeaversPickIsKept,
        &["608.2h"],
        &["a-creature-kept-by-a-player-who-left-goes-with-its-owners-rest"],
    ),
    (
        M::EachPickRestBeforeTheChoices,
        &["608.2h"],
        &[
            "a-creature-back-with-a-player-who-had-chosen-is-sacrificed-with-the-rest",
            "a-creature-back-with-the-chooser-and-not-chosen-is-sacrificed-with-the-rest",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChooserIsController, "gx-compile::routine::choose_act"),
    (M::ChooseActMovesAll, "gx-compile::routine::choose_act"),
    (M::ChooseRestIncludesPicks, "gx-compile::routine::choose_act::rest"),
    (M::ChooseRestControllerOnly, "gx-compile::routine::choose_act::rest"),
    (M::ChooseKindsFirstOnly, "gx-compile::routine::choose_act::kinds"),
    (M::ChooseKindsOwnOnly, "gx-compile::routine::choose_act::kinds"),
    (M::ChooseKindsByKind, "gx-compile::routine::choose_act::kinds"),
    (M::ChooseActGreatestIgnored, "gx-front::lower::lanes::choose_act"),
    (M::ChooseEachControllerChooses, "gx-compile::routine::choose_act::each"),
    (M::ChooseEachFirstOpponent, "gx-compile::routine::choose_act::each"),
    (M::EachSearchInTurn, "gx-compile::routine::players::together"),
    (M::EachChooseMoveInTurn, "gx-compile::routine::players::chosen"),
    (M::YardsOwnOnly, "gx-compile::routine::put_from_hand"),
    (M::YoursPutUnderChooser, "gx-compile::routine::put_from_hand"),
    (M::ChooseActOffersAnyState, "gx-compile::routine::choose_act"),
    (M::PickedTogetherMoveApart, "gx-compile::routine::pick_together"),
    (M::PickedTogetherOfferedAgain, "gx-compile::routine::pick_together"),
    (M::EachPickKeepsTheLast, "gx-compile::routine::pick"),
    (M::EachPickRestOfTheLast, "gx-compile::routine::pick"),
    (M::KindsChosenApart, "gx-front::lower::lanes::pick_set"),
    (M::KindsOfCardsShared, "gx-front::lower::lanes::pick_set"),
    (M::KindsGivenUpMayBeOne, "gx-compile::routine::pick"),
    (M::EquipmentLooseByThePut, "gx-front::lower::attach"),
    (M::ExiledCardCopiedPlainly, "gx-front::lower::lanes::m1p_copytok"),
    (M::RestOfTheKindsAlone, "gx-compile::routine::pick"),
    (M::EachPickRestBeforeTheChoices, "gx-compile::routine::pick"),
    (M::LeaversPickIsKept, "gx-compile::routine::pick"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ChooserIsController => "chooser-is-controller",
        M::ChooseActMovesAll => "choose-act-moves-all",
        M::ChooseRestIncludesPicks => "choose-rest-includes-picks",
        M::ChooseRestControllerOnly => "choose-rest-controller-only",
        M::ChooseKindsFirstOnly => "choose-kinds-first-only",
        M::ChooseKindsOwnOnly => "choose-kinds-own-only",
        M::ChooseKindsByKind => "choose-kinds-by-kind",
        M::ChooseActGreatestIgnored => "choose-act-greatest-ignored",
        M::ChooseEachControllerChooses => "choose-each-controller-chooses",
        M::ChooseEachFirstOpponent => "choose-each-first-opponent",
        M::EachSearchInTurn => "each-search-in-turn",
        M::EachChooseMoveInTurn => "each-choose-move-in-turn",
        M::YardsOwnOnly => "yards-own-only",
        M::YoursPutUnderChooser => "yours-put-under-chooser",
        M::ChooseActOffersAnyState => "choose-act-offers-any-state",
        M::PickedTogetherMoveApart => "cards-picked-together-move-apart",
        M::PickedTogetherOfferedAgain => "cards-picked-together-again",
        M::EachPickKeepsTheLast => "each-pick-keeps-the-last",
        M::EachPickRestOfTheLast => "each-pick-rest-of-the-last",
        M::KindsChosenApart => "kinds-chosen-apart",
        M::KindsOfCardsShared => "kinds-of-cards-shared",
        M::KindsGivenUpMayBeOne => "kinds-given-up-may-be-one",
        M::EquipmentLooseByThePut => "equipment-loose-by-the-put",
        M::ExiledCardCopiedPlainly => "exiled-card-copied-plainly",
        M::RestOfTheKindsAlone => "rest-of-the-kinds-alone",
        M::EachPickRestBeforeTheChoices => "each-pick-rest-before-the-choices",
        M::LeaversPickIsKept => "leavers-pick-is-kept",
    }
}
