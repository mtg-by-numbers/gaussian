// group: CrCompileMayMill + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_may_mill`: the wrong compile of an optional
//! action that can't be done (CR 608.2d), a mill (CR 701.17b), a destruction (CR 702.12b) or the
//! put of a card a search did not find, a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileMayMill;
    /// An optional mill of N cards is asked even when the library holds fewer than N, so the
    /// player is offered an action they can't choose (wrong, CR 701.17b, 608.2d).
    MayMillAskedShort,
    /// "You may destroy it. If you do, ..." is asked about a permanent with indestructible, and
    /// a yes counts as done (wrong, CR 608.2d, 702.12b).
    DestroyIndestructibleAsks,
    /// "You may put that card onto the battlefield" is asked when the search found no card
    /// (wrong, CR 608.2d).
    MayPutNothingAsks,
    /// "Tap or untap", "add or remove a counter" and "turn face up or put a counter" offer the
    /// action that can't be done now, and so do fabricate and endure and every "you may" (wrong, CR 608.2d).
    ImpossibleOptionOffered,
    /// "Unlock a locked door of a Room" offers a Room with no locked door (wrong, CR 709.5f).
    DoorOfAnyRoom,
    /// A card with bestow is an Aura wherever it is, not only as a spell cast bestowed (wrong, CR 702.103b).
    BestowCardIsAnAura,
    /// "You may untap it and remove it from combat" is not asked about an untapped creature, though it can still be
    /// removed (wrong, CR 608.2d).
    OneImpossiblePartIsEnough,
    /// "This creature may become a copy of it" is not asked once that creature has left, though it is copied as it last
    /// existed (wrong, CR 608.2d, 608.2h).
    WhatHasLeftIsNotCopied,
    /// "Tap all" or "untap all" is not offered while there is none to tap or untap, though it
    /// applies to however many there are (wrong, CR 608.2d).
    AllOfNoneImpossible,
    /// "You may attach it" is asked with nothing to attach or nothing left to attach it to
    /// (wrong, CR 608.2d, 701.3b).
    MayAttachNothingAsks,
    /// "You may cast it, once each turn" is used up by the offer, with nothing cast (wrong, CR
    /// 603.2h).
    OnceMarkWithoutTheCast,
    /// "You may cast an instant or sorcery spell" and "a noncreature spell" ask the front face
    /// its card shows, not the face the spell would have (wrong, CR 601.3e).
    CastTypeAskedOfTheCard,
    /// "If an instant or sorcery spell cast this way" is any spell cast this way (wrong, CR 614.1a).
    CastExilesEvery,
    /// "For each opponent, you may cast up to one target card" casts only that of the first opponent
    /// (wrong, CR 608.2c, 608.2g).
    CastOfTargetsReadsTheFirst,
    /// "Tap any number. When you do" makes no trigger for a tap of none (wrong, CR 107.1c,
    /// 603.12).
    TapOfNoneIsNotDone,
    /// "Each player mills" is an event for each player, not one (wrong, CR 101.4, 701.17a).
    EachPlayerMillsInTurn,
    /// Multi-player top exile, exile-until, and reveal-until-graveyard emit one batch per player
    /// instead of one combined batch (wrong, CR 101.4, 406.1, 701.20a).
    EachPlayerExilesInTurn,
    /// "Each player exiles cards until" exiles the last player's cards alone (wrong, CR 101.4).
    EachExileOfTheLastPlayer,
    /// "Exile the top card as many times as you choose" exiles one card at most (wrong, CR 608.2c).
    ExileWhileYouMayOnce,
    /// The same exile asks nobody and takes the whole library (wrong, CR 608.2d).
    ExileWhileYouMayUnasked,
    /// "Each player who owns a spell cast this way" is nobody (wrong, CR 608.2c).
    SpellsCastThisWayForgotten,
    /// Every spell on the stack counts as cast this way (wrong, CR 608.2c).
    SpellsCastThisWayAreTheStack,
    /// "Mill four cards. When you do" makes its trigger for a mill of fewer (wrong, CR 603.12,
    /// 701.17b).
    ReflexiveAfterAPart,
}

const WHILE: &str =
    "a-real-sorcery-exiles-cards-while-its-player-likes-and-casts-them-at-thirteen";
const WHILE_OVER: &str = "a-real-sorcery-that-exiled-more-than-thirteen-casts-none-of-them";
const WHILE_LAST: &str = "a-real-sorcery-exiles-the-last-card-of-a-library-and-asks-no-more";
const WHILE_NONE: &str = "a-real-sorcery-whose-player-exiles-no-card-casts-none";
const OF_EACH: &str =
    "a-real-ruler-casts-a-card-of-each-opponents-graveyard-and-its-owner-loses-that-much";
const OF_ONE: &str = "a-real-ruler-casts-one-of-the-exiled-cards-and-only-its-owner-loses-life";
const AMONG_THEIRS: &str = "a-real-spell-casts-among-the-cards-each-opponent-exiled";
const AMONG_ALL: &str = "a-real-dinosaur-casts-among-the-cards-every-player-exiled";
const AMONG_REST: &str = "a-real-orc-casts-two-of-the-cards-an-opponent-did-not-choose";
const GRANTED: &str =
    "a-real-sorcery-lets-its-caster-cast-what-each-opponent-exiled-this-turn";
const NOT_ASKED: &str = "an-optional-mill-the-library-cannot-meet-is-not-asked";
const DESTROY: &str = "a-real-optional-destruction-is-not-asked-about-an-indestructible-artifact";
const PUT: &str = "a-real-optional-put-is-not-asked-when-the-search-found-nothing";
const REMOVE: &str = "a-real-choice-to-remove-a-counter-is-not-offered-where-there-is-none";
const FACE_UP: &str = "a-real-choice-to-turn-face-up-is-not-offered-for-a-face-up-creature";
const COPY: &str = "a-real-choice-to-become-a-copy-is-not-offered-once-the-creature-has-left";
const NO_BIRD: &str = "an-artifact-that-left-is-not-asked-to-become-a-creature";
const NO_COLOUR: &str = "a-creature-that-left-is-not-asked-to-become-any-colour";
const NO_POWER: &str = "a-dinosaur-that-left-is-not-asked-to-take-a-power";
const NO_ATTACKER: &str = "an-attacker-that-left-is-not-asked-to-become-a-creature";
const TAPPED: &str = "a-real-tap-or-untap-offers-only-what-can-be-done";

const EQUIPMENT_GONE: &str = "a-real-equipment-that-has-left-gives-the-creature-nothing";
const NO_HOST: &str = "a-real-optional-attach-is-not-asked-when-the-creature-has-left";
const NO_COUNTER: &str = "a-real-optional-counter-is-not-asked-when-the-source-has-left";
const NO_COUNTERS: &str =
    "a-real-counter-for-a-creature-that-entered-is-not-asked-when-it-has-left";
const NO_TAP: &str = "a-real-optional-tap-is-not-asked-on-a-tapped-creature";
const NO_KIN: &str = "a-real-aura-is-not-returned-with-no-creature-of-the-type-that-died";
const NO_FIT: &str = "a-real-aura-is-not-returned-to-a-creature-it-cannot-enchant";
const CARD_OR_DOOR: &str =
    "a-real-creature-returns-an-enchantment-card-or-unlocks-a-door-until-neither-is-there";
const UNTAP_GONE: &str = "a-real-may-untap-is-not-asked-once-the-permanent-has-left";
const PHASED: &str = "a-real-may-untap-is-not-asked-of-a-phased-out-creature";
const NO_TRANSFORM: &str = "a-real-optional-transform-is-not-asked-when-the-source-has-left";
const NO_TRANSFORM_NO_HOST: &str = "a-real-transform-and-attach-is-not-asked-when-the-source-has-left";
const NO_FLIP: &str = "a-real-flip-is-not-asked-when-the-creature-has-left";
const NO_EXCHANGE: &str = "a-real-exchange-of-control-is-not-asked-when-the-enchantment-has-left";
const NO_SUSPICION: &str = "a-real-suspicion-is-not-asked-of-an-attacker-that-has-left";
const BLOCKED_GONE: &str = "a-real-blocked-attacker-that-has-left-is-not-asked-about";
const COPY_LEFT: &str = "a-real-copy-of-a-creature-that-has-left-is-still-asked-for";
const COPY_FLYER: &str = "a-real-copy-of-a-flyer-that-has-left-is-still-asked-for";
const COPY_FACE_DOWN: &str = "a-real-copy-of-a-face-down-creature-that-has-left-is-still-asked-for";
const COPY_CARD: &str = "a-real-copy-of-a-card-that-has-left-its-graveyard-is-still-asked-for";
const ONE_LEFT: &str = "a-real-division-of-counters-is-asked-for-while-one-target-is-left";
const STILL_BLOCKED: &str = "a-real-untapped-blocked-attacker-may-still-be-removed-from-combat";

const FABRICATE: &str = "a-real-fabricate-creature-takes-counters-or-servos";
const ENDURE: &str = "a-real-endure-with-the-creature-gone-makes-the-token-and-asks-nothing";
const EVERY: &str = "a-real-tap-all-or-untap-all-is-offered-with-none-to-tap";
const NO_EQUIPMENT: &str = "a-real-creature-that-returns-asks-nothing-with-no-equipment-there";
const HOST_GONE: &str = "a-real-artifact-creature-that-has-left-asks-about-no-equipment";
const DECLINED: &str = "a-real-artifact-whose-cast-is-turned-down-offers-one-again-in-the-turn";
const NONCREATURE: &str = "a-real-free-cast-of-a-noncreature-spell-is-of-the-adventure";
const SORCERY: &str = "a-real-free-cast-of-sorceries-is-of-the-adventure-of-a-creature";
const NONE_TAPPED: &str = "a-real-saga-taps-no-artifact-and-its-trigger-is-still-made";
const NONE_THERE: &str = "a-real-saga-with-no-artifact-to-tap-still-makes-its-trigger";
const SHORT_MILL: &str = "a-real-when-you-do-waits-for-the-whole-mill";
const SHORT_DRAW: &str = "a-real-when-you-do-waits-for-the-whole-draw";

const ONE_CARD: &str = "a-real-choice-to-discard-two-is-not-offered-to-a-player-with-one-card";

const TARGETS: &str = "a-real-mill-by-any-number-of-target-players-is-one-event";
const HALF: &str = "a-real-mill-of-half-a-library-by-each-opponent-is-one-event";
const TOGETHER: &str =
    "a-real-commander-puts-counters-on-as-many-creatures-as-cards-were-milled-at-once";

const EXILE_TOP: &str = "a-real-exile-top-of-each-players-library-is-one-event";
const EXILE_TOP_X: &str = "a-real-exile-top-x-of-each-players-library-is-one-event";
const EXILE_TOP_DOWN: &str = "a-real-exile-top-face-down-of-each-players-library-is-one-event";
const EXILE_UNTIL: &str = "a-real-exile-until-by-each-opponent-is-one-event";
const EXILE_UNTIL_MV: &str = "a-real-exile-until-mana-value-by-each-opponent-is-one-event";
const REVEAL_UNTIL_GY: &str = "a-real-reveal-until-land-to-graveyard-by-each-opponent-is-one-event";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MayMillAskedShort, &["608.2d"], &[NOT_ASKED]),
    (
        M::BestowCardIsAnAura,
        &["702.103b"],
        &["a-real-mill-put-offers-a-curse-and-a-bestow-creature-on-an-empty-battlefield"],
    ),
    (M::DestroyIndestructibleAsks, &["608.2d"], &[DESTROY]),
    (M::MayPutNothingAsks, &["608.2d"], &[PUT]),
    (
        M::ImpossibleOptionOffered,
        &["608.2d", "101.3", "701.26a"],
        &[
            REMOVE,
            FACE_UP,
            COPY,
            TAPPED,
            ONE_CARD,
            NO_BIRD,
            NO_COLOUR,
            NO_POWER,
            NO_ATTACKER,
            EQUIPMENT_GONE,
            NO_HOST,
            NO_COUNTER,
            NO_COUNTERS,
            NO_TAP,
            PHASED,
            NO_TRANSFORM,
            NO_FLIP,
            NO_EXCHANGE,
            NO_SUSPICION,
            BLOCKED_GONE,
        ],
    ),
    (M::ImpossibleOptionOffered, &["701.26b"], &[UNTAP_GONE]),
    (M::ImpossibleOptionOffered, &["709.5f"], &[CARD_OR_DOOR]),
    (M::DoorOfAnyRoom, &["709.5f"], &[CARD_OR_DOOR]),
    (M::ImpossibleOptionOffered, &["608.2d"], &[NO_TRANSFORM_NO_HOST]),
    (
        M::ImpossibleOptionOffered,
        &["608.2d"],
        &[NO_KIN, NO_FIT],
    ),
    (
        M::OneImpossiblePartIsEnough,
        &["608.2d"],
        &[STILL_BLOCKED, ONE_LEFT],
    ),
    (
        M::WhatHasLeftIsNotCopied,
        &["608.2d"],
        &[COPY_LEFT, COPY_FLYER, COPY_CARD, COPY_FACE_DOWN],
    ),
    (M::ImpossibleOptionOffered, &["702.123a"], &[FABRICATE]),
    (M::ImpossibleOptionOffered, &["701.63a"], &[ENDURE]),
    (M::AllOfNoneImpossible, &["701.26b"], &[EVERY]),
    (
        M::MayAttachNothingAsks,
        &["608.2d"],
        &[NO_EQUIPMENT, HOST_GONE],
    ),
    (M::OnceMarkWithoutTheCast, &["608.2g"], &[DECLINED]),
    (
        M::CastOfTargetsReadsTheFirst,
        &["608.2g"],
        &[
            "a-real-avatar-casts-a-card-of-each-opponents-graveyard-in-the-order-chosen",
            "a-real-avatar-casts-the-other-cards-when-one-target-has-left",
            "a-real-avatar-casts-a-card-whose-added-cost-is-the-avatar",
        ],
    ),
    (M::CastExilesEvery, &["614.1a"], &["a-card-a-real-thief-casts-is-exiled-when-countered-only-if-it-was-cast-as-a-sorcery"]),
    (
        M::CastTypeAskedOfTheCard,
        &["601.3e"],
        &[NONCREATURE, SORCERY],
    ),
    (
        M::TapOfNoneIsNotDone,
        &["107.1c"],
        &[NONE_TAPPED, NONE_THERE],
    ),
    (
        M::EachPlayerMillsInTurn,
        &["701.17a"],
        &[TOGETHER, TARGETS, HALF],
    ),
    (
        M::EachPlayerExilesInTurn,
        &["406.1"],
        &[
            EXILE_TOP,
            EXILE_TOP_X,
            EXILE_TOP_DOWN,
            EXILE_UNTIL,
            EXILE_UNTIL_MV,
        ],
    ),
    (M::EachPlayerExilesInTurn, &["701.20b"], &[REVEAL_UNTIL_GY]),
    (
        M::EachExileOfTheLastPlayer,
        &["406.1"],
        &[AMONG_THEIRS, AMONG_ALL, AMONG_REST, GRANTED],
    ),
    (M::ExileWhileYouMayOnce, &["406.1"], &[WHILE, WHILE_OVER]),
    (
        M::ExileWhileYouMayUnasked,
        &["406.1"],
        &[WHILE, WHILE_OVER, WHILE_LAST, WHILE_NONE],
    ),
    (
        M::SpellsCastThisWayForgotten,
        &["406.1"],
        &[OF_EACH, OF_ONE],
    ),
    (
        M::SpellsCastThisWayAreTheStack,
        &["406.1"],
        &["a-real-ruler-counts-no-spell-that-was-on-the-stack-before"],
    ),
    (
        M::ReflexiveAfterAPart,
        &["603.3d"],
        &[SHORT_MILL, SHORT_DRAW],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::MayMillAskedShort, "gx-compile::routine::flow"),
    (M::DestroyIndestructibleAsks, "gx-compile::routine::flow"),
    (M::MayPutNothingAsks, "gx-compile::routine::flow"),
    (M::ImpossibleOptionOffered, "gx-compile::routine::flow"),
    (M::DoorOfAnyRoom, "gx-front::lower::lanes::pick_set"),
    // The row of 702.103b names the function that makes only the face that is cast an Aura.
    (M::BestowCardIsAnAura, "gx-compile::bestow::face"),
    (M::OneImpossiblePartIsEnough, "gx-compile::routine::flow"),
    (M::WhatHasLeftIsNotCopied, "gx-compile::routine::flow"),
    (M::AllOfNoneImpossible, "gx-compile::routine::flow"),
    (M::MayAttachNothingAsks, "gx-compile::routine::flow"),
    (M::OnceMarkWithoutTheCast, "gx-compile::routine::flow"),
    (M::CastTypeAskedOfTheCard, "gx-compile::effects"),
    (M::CastExilesEvery, "gx-compile::effects"),
    (M::CastOfTargetsReadsTheFirst, "gx-compile::effects"),
    (M::TapOfNoneIsNotDone, "gx-compile::routine::reflexive"),
    (
        M::EachPlayerMillsInTurn,
        "gx-compile::routine::mill_this_way",
    ),
    (
        M::EachPlayerExilesInTurn,
        "gx-compile::routine::mill_this_way",
    ),
    (
        M::EachExileOfTheLastPlayer,
        "gx-compile::routine::mill_this_way",
    ),
    (
        M::ExileWhileYouMayOnce,
        "gx-compile::routine::m1p_reveal",
    ),
    (
        M::ExileWhileYouMayUnasked,
        "gx-compile::routine::m1p_reveal",
    ),
    (
        M::SpellsCastThisWayForgotten,
        "gx-compile::routine::play_shown",
    ),
    (
        M::SpellsCastThisWayAreTheStack,
        "gx-compile::routine::play_shown",
    ),
    (
        M::ReflexiveAfterAPart,
        "gx-compile::routine::reflexive_counter",
    ),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayMillAskedShort => "may-mill-asked-short",
        M::DestroyIndestructibleAsks => "may-destroy-indestructible-asks",
        M::MayPutNothingAsks => "may-put-nothing-asks",
        M::ImpossibleOptionOffered => "impossible-option-offered",
        M::DoorOfAnyRoom => "door-picked-of-any-room",
        M::BestowCardIsAnAura => "bestow-card-is-an-aura",
        M::OneImpossiblePartIsEnough => "one-impossible-part-is-enough",
        M::WhatHasLeftIsNotCopied => "what-has-left-cannot-be-copied",
        M::AllOfNoneImpossible => "all-of-none-is-impossible",
        M::MayAttachNothingAsks => "may-attach-nothing-asks",
        M::OnceMarkWithoutTheCast => "once-mark-without-the-cast",
        M::CastTypeAskedOfTheCard => "cast-type-asked-of-the-card",
        M::CastExilesEvery => "cast-exiles-every-spell",
        M::CastOfTargetsReadsTheFirst => "cast-of-targets-reads-the-first",
        M::TapOfNoneIsNotDone => "tap-of-none-is-not-done",
        M::EachPlayerMillsInTurn => "each-player-mills-in-turn",
        M::EachPlayerExilesInTurn => "each-player-exiles-in-turn",
        M::EachExileOfTheLastPlayer => "each-exile-of-the-last-player",
        M::ExileWhileYouMayOnce => "exile-while-you-may-once",
        M::ExileWhileYouMayUnasked => "exile-while-you-may-unasked",
        M::SpellsCastThisWayForgotten => "spells-cast-this-way-forgotten",
        M::SpellsCastThisWayAreTheStack => "spells-cast-this-way-are-the-stack",
        M::ReflexiveAfterAPart => "reflexive-after-a-part",
    }
}
