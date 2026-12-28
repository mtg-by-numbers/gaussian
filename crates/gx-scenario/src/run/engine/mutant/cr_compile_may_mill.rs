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
    /// action that can't be done now, and so do fabricate and endure (wrong, CR 608.2d).
    ImpossibleOptionOffered,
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
    /// "Tap any number. When you do" makes no trigger for a tap of none (wrong, CR 107.1c,
    /// 603.12).
    TapOfNoneIsNotDone,
    /// "Each player mills" is an event for each player, not one (wrong, CR 101.4, 701.17a).
    EachPlayerMillsInTurn,
    /// Multi-player top exile, exile-until, and reveal-until-graveyard emit one batch per player
    /// instead of one combined batch (wrong, CR 101.4, 406.1, 701.20a).
    EachPlayerExilesInTurn,
    /// "Mill four cards. When you do" makes its trigger for a mill of fewer (wrong, CR 603.12,
    /// 701.17b).
    ReflexiveAfterAPart,
}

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
    (M::DestroyIndestructibleAsks, &["608.2d"], &[DESTROY]),
    (M::MayPutNothingAsks, &["608.2d"], &[PUT]),
    (
        M::ImpossibleOptionOffered,
        &["608.2d", "101.3", "701.26a"],
        &[REMOVE, FACE_UP, COPY, TAPPED, ONE_CARD, NO_BIRD, NO_COLOUR, NO_POWER, NO_ATTACKER],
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
    (M::AllOfNoneImpossible, "gx-compile::routine::flow"),
    (M::MayAttachNothingAsks, "gx-compile::routine::flow"),
    (M::OnceMarkWithoutTheCast, "gx-compile::routine::flow"),
    (M::CastTypeAskedOfTheCard, "gx-compile::effects"),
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
        M::AllOfNoneImpossible => "all-of-none-is-impossible",
        M::MayAttachNothingAsks => "may-attach-nothing-asks",
        M::OnceMarkWithoutTheCast => "once-mark-without-the-cast",
        M::CastTypeAskedOfTheCard => "cast-type-asked-of-the-card",
        M::TapOfNoneIsNotDone => "tap-of-none-is-not-done",
        M::EachPlayerMillsInTurn => "each-player-mills-in-turn",
        M::EachPlayerExilesInTurn => "each-player-exiles-in-turn",
        M::ReflexiveAfterAPart => "reflexive-after-a-part",
    }
}
