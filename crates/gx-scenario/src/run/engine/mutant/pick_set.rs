// group: PickSet + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pick_set`: the wrong engines of objects
//! picked out of a set by a player or at random and kept for the instructions
//! after it (CR 608.2c, 608.2d): engine points in `gx-core` ([`POINTS`]) and
//! wrong compiles ([`toggle`]); debug builds only.

#![allow(clippy::enum_variant_names)]

group! {
    PickSet;
    /// The first object left is picked, whatever was drawn (wrong, CR 608.2h).
    PickAtRandomTakesFirst,
    /// An object already picked can be drawn again (wrong, CR 608.2h).
    PickAtRandomRepeats,
    /// What is destroyed at random can be an indestructible one (wrong, rulings of 2018-04-27).
    ChanceDestroysIndestructible,
    /// Fewer than an exact number may be picked, and "up to" asks for all of
    /// them (wrong, CR 608.2d).
    PickUpToSwapped,
    /// The first player left is chosen, whatever was drawn (wrong, CR 608.2h).
    SeatAtRandomTakesFirst,
    /// Any objects may be picked together, whatever they must differ in or may add up to (wrong, CR
    /// 608.2d).
    PickRuleIgnored,
    /// A card of two types picked for each card type keeps the first type it stood for (wrong, CR 608.2d).
    CardTypeFirstKept,
    /// A card picked for each permanent type may stand for kindred, instant or sorcery (wrong, CR
    /// 110.4, 608.2d).
    PermanentTypeAny,
    /// A total-power pick caps its picks to what fits at the start, shutting out a larger creature
    /// after a negative-power pick (wrong, CR 107.1b).
    TotalPowerClampsAtStart,
    /// Of a real card's face-up and face-down piles the face-down one is shown (wrong, CR 700.3).
    FaceDownPileIsShown,
    /// A face-down pile that a real card has put into a hand is known to every player there
    /// (wrong, CR 700.3).
    FaceDownPileIsTold,
    /// What each player may put onto the battlefield from their hand enters under the control of the
    /// ability's controller (wrong, CR 101.4, 110.2a).
    EachPickEntersUnderYou,
    /// A rule "as long as an opponent has more" is there whatever they have (wrong, CR 611.3a).
    RuleWithNobodyAhead,
    /// A player chooses one of the face-down cards in exile that nobody may look at (wrong, CR 406.4).
    UnseenCardIsChosen,
    /// "You may play one of them" offers no land (wrong, CR 305.4, 601.1).
    PlayOneOfThemCasts,
    /// A MIN fold over a kept set initializes the accumulator to 0 instead of i16::MAX (wrong, CR 608.2c).
    MinFoldInitializesZero,
    /// A MAX fold over a moved or kept set initializes the accumulator to 0 instead of -i16::MAX (wrong, CR 107.1b).
    MaxFoldInitializesZero,
    /// A player-or-planeswalker recipient choice offers only the player and never their
    /// planeswalkers (wrong, CR 608.2d).
    RecipientChoicePlayerOnly,
    /// A pick that must be of an object not picked before drops that constraint in lowering, so
    /// the objects picked before are still offered to the next pick (wrong, CR 608.2d).
    UnpickedIgnored,
    /// The objects picked before are still offered to the next pick (wrong, CR 608.2d).
    UnpickedNotDropped,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PickAtRandomTakesFirst, "random-pick-takes-first"),
    (M::PickAtRandomRepeats, "random-pick-repeats"),
    (M::SeatAtRandomTakesFirst, "random-seat-takes-first"),
    (M::PickRuleIgnored, "pick-rule-ignored"),
    (M::CardTypeFirstKept, "card-type-first-kept"),
    (M::PermanentTypeAny, "permanent-type-any"),
    (M::TotalPowerClampsAtStart, "total-power-clamps-at-start"),
    (M::RecipientChoicePlayerOnly, "recipient-choice-player-only"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::PickUpToSwapped => Some("pick-up-to-swapped"),
        M::ChanceDestroysIndestructible => Some("chance-destroys-indestructible"),
        M::FaceDownPileIsShown => Some("piles-show-the-face-down-one"),
        M::FaceDownPileIsTold => Some("face-down-pile-is-told"),
        M::EachPickEntersUnderYou => Some("each-pick-enters-under-you"),
        M::RuleWithNobodyAhead => Some("rule-with-nobody-ahead"),
        M::UnseenCardIsChosen => Some("unseen-card-is-chosen"),
        M::PlayOneOfThemCasts => Some("play-one-of-them-casts"),
        M::MinFoldInitializesZero => Some("min-fold-initializes-zero"),
        M::MaxFoldInitializesZero => Some("max-fold-initializes-zero"),
        M::UnpickedIgnored => Some("unpicked-ignored"),
        M::UnpickedNotDropped => Some("unpicked-not-dropped"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PickAtRandomTakesFirst,
        &["608.2h"],
        &["a-real-spell-returns-two-cards-drawn-at-random"],
    ),
    (
        M::SeatAtRandomTakesFirst,
        &["608.2h", "118.12"],
        &[
            "a-real-creature-attacks-the-opponent-chance-named",
            "a-real-opponent-chance-named-may-sacrifice-to-take-no-damage",
        ],
    ),
    (
        M::PickAtRandomRepeats,
        &["608.2h"],
        &["a-real-spell-returns-two-cards-drawn-at-random"],
    ),
    (
        M::ChanceDestroysIndestructible,
        &["608.2h"],
        &["a-real-enchantment-destroys-one-at-random-of-those-that-can-be"],
    ),
    (
        M::PickUpToSwapped,
        &["608.2d"],
        &["a-real-spell-returns-up-to-as-many-as-the-colours-spent"],
    ),
    (
        M::EachPickEntersUnderYou,
        &["101.4"],
        &["a-real-offer-to-each-opponent-puts-all-they-picked-from-hand-at-once"],
    ),
    (
        M::RuleWithNobodyAhead,
        &["611.3a"],
        &[
            "a-real-permission-to-play-lands-from-the-top-while-an-opponent-has-more",
            "a-real-permission-ends-with-the-opponent-who-had-more-lands",
        ],
    ),
    (
        M::UnseenCardIsChosen,
        &["406.4"],
        &["a-real-wall-returns-at-random-one-of-the-cards-nobody-may-look-at"],
    ),
    (
        M::PlayOneOfThemCasts,
        &["305.4"],
        &["a-real-bear-plays-one-of-the-two-cards-it-hid"],
    ),
    (
        M::FaceDownPileIsShown,
        &["700.3"],
        &[
            "a-real-face-down-pile-is-chosen-unseen",
            "a-real-face-up-pile-is-chosen-and-the-other-is-buried",
        ],
    ),
    (
        M::FaceDownPileIsTold,
        &["700.3"],
        &[
            "a-real-face-down-pile-is-chosen-unseen",
            "a-real-creature-whose-controller-gets-the-face-down-pile",
        ],
    ),
    (
        M::PickRuleIgnored,
        &["608.2d", "701.8a", "701.23", "201.2b", "709.4b"],
        &[
            "cards-picked-for-different-names-have-no-name-of-a-split-card-among-them",
            "a-split-card-is-picked-by-the-mana-value-of-both-halves",
            "a-real-search-finds-cards-of-different-names-only",
            "a-real-death-puts-permanent-cards-of-total-mana-value-four-onto-the-battlefield",
            "a-creature-of-each-power-is-chosen-and-the-others-are-destroyed",
            "creatures-of-different-powers-are-picked-one-of-each-power",
            "cards-of-different-mana-values-return-one-of-each",
            "permanent-cards-of-different-names-return-one-of-each",
            "picks-stay-within-their-total-mana-value",
            "picks-stay-within-the-power-the-dying-creature-had",
            "a-real-spell-exiles-a-card-for-each-card-type-and-casts-one-of-four",
            "a-real-spell-that-exiles-three-cards-of-different-card-types-casts-none",
            "a-real-creature-takes-a-revealed-card-for-each-card-type-and-puts-the-rest-under-the-library",
        ],
    ),
    (
        M::CardTypeFirstKept,
        &["608.2d"],
        &["a-real-spell-exiles-a-card-for-each-card-type-and-casts-one-of-four"],
    ),
    (
        M::PermanentTypeAny,
        &["608.2d"],
        &["a-real-spell-returns-a-card-for-each-permanent-type-and-costs-life-for-each"],
    ),
    (
        M::TotalPowerClampsAtStart,
        &["608.2d"],
        &[
            "a-negative-power-pick-makes-room-for-a-larger-creature-in-a-total-power-choice",
            "a-negative-power-creature-keeps-a-total-power-choice-open-after-hitting-the-cap",
            "a-total-power-choice-can-stop-with-done-while-a-negative-power-pick-could-make-room",
        ],
    ),
    (
        M::MinFoldInitializesZero,
        &["608.2h"],
        &["a-real-power-difference-spell-pumps-and-grants-trample-to-chosen-pair"],
    ),
    (
        M::MaxFoldInitializesZero,
        &["608.2h"],
        &["r05-04cc9177-both-negative-power"],
    ),
    (
        M::RecipientChoicePlayerOnly,
        &["608.2h"],
        &[
            "random-opponent-or-their-planeswalker-takes-first-spell-damage",
            "enchanted-players-upkeep-damages-player-or-their-planeswalker",
        ],
    ),
    (
        M::UnpickedIgnored,
        &["608.2d"],
        &["a-real-sorcery-reveals-ten-and-opponents-pick-in-turn-order"],
    ),
    (
        M::UnpickedNotDropped,
        &["608.2d"],
        &["a-real-sorcery-reveals-ten-and-opponents-pick-in-turn-order"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PickAtRandomTakesFirst, "gx-core::exec::choice"),
    (M::PickAtRandomRepeats, "gx-core::exec::choice"),
    (M::SeatAtRandomTakesFirst, "gx-core::exec::choice"),
    (M::PickUpToSwapped, "gx-compile::routine::pick"),
    (M::ChanceDestroysIndestructible, "gx-front::lower::lanes::pick_set"),
    (M::PickRuleIgnored, "gx-core::control::choose::rule"),
    (M::CardTypeFirstKept, "gx-core::control::choose::rule"),
    (M::PermanentTypeAny, "gx-core::control::choose::rule"),
    (M::TotalPowerClampsAtStart, "gx-core::control::choose"),
    (M::RecipientChoicePlayerOnly, "gx-core::control::choose::mixed"),
    (M::UnpickedIgnored, "gx-front::lower::lanes::pick_set"),
    (M::UnpickedNotDropped, "gx-compile::routine::pick"),
    (M::FaceDownPileIsShown, "gx-front::lower::lanes::pick_set"),
    (M::FaceDownPileIsTold, "gx-compile::routine::pile"),
    (M::EachPickEntersUnderYou, "gx-front::lower::lanes::pick_set"),
    (M::RuleWithNobodyAhead, "gx-compile::player_rule"),
    (M::UnseenCardIsChosen, "gx-compile::routine::linked"),
    (M::PlayOneOfThemCasts, "gx-compile::effects::play"),
    (M::MinFoldInitializesZero, "gx-compile::routine::mill_this_way"),
    (M::MaxFoldInitializesZero, "gx-compile::routine::mill_this_way"),
];
