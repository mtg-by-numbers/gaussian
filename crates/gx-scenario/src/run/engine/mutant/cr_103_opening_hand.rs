// group: Cr103OpeningHand + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_103_opening_hand`: the engine points of the actions with
//! cards in an opening hand (CR 103.6; `gx_core::control::game::opening`). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points").

group! {
    Cr103OpeningHand;
    /// No player may act with their opening hand (wrong, CR 103.6).
    OpeningHandNotOffered,
    /// The player after the starting player acts first (wrong, CR 103.6).
    SecondSeatOpensFirst,
    /// A player takes one action, not any number (wrong, CR 103.6).
    OpeningHandOneAction,
    /// A card is revealed any number of times (wrong, CR 103.6b).
    OpeningHandRevealedAgain,
    /// The other players do not see the card revealed (wrong, CR 103.6b).
    OpeningHandUnseen,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OpeningHandNotOffered, "opening-hand-not-offered"),
    (M::SecondSeatOpensFirst, "opening-hand-late"),
    (M::OpeningHandOneAction, "opening-hand-one-action"),
    (M::OpeningHandRevealedAgain, "opening-hand-revealed-again"),
    (M::OpeningHandUnseen, "opening-hand-unseen"),
];

const TURN_ORDER: &str = "real-opening-hands-are-acted-with-in-turn-order-from-the-starting-player";
const AFTER: &str = "a-real-permanent-sees-the-creature-its-player-begins-with-after-it";
const BEFORE: &str = "a-real-permanent-does-not-see-the-creature-its-player-began-with-before-it";
const KEPT: &str = "a-real-opening-hand-after-a-mulligan-is-the-hand-that-was-kept";
const GONE: &str = "a-real-card-revealed-from-an-opening-hand-acts-though-it-has-left-the-hand";
const LEFT: &str = "a-player-who-left-in-the-mulligans-acts-with-no-opening-hand";
const OWN: &str = "a-real-card-revealed-from-an-opening-hand-acts-at-its-player-s-first-upkeep";
const FIRST: &str = "a-real-card-revealed-from-an-opening-hand-acts-at-the-first-upkeep-of-the-game";

const MANA: &str = "a-real-card-revealed-from-an-opening-hand-adds-mana-at-its-player-s-first-main-phase";
const DRAIN: &str = "a-real-card-revealed-from-an-opening-hand-drains-each-opponent-at-the-first-upkeep";
const LOOK: &str = "a-real-card-revealed-from-an-opening-hand-looks-at-the-top-four-cards-at-the-first-upkeep";

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OpeningHandNotOffered,
        &["103.6", "103.6a"],
        &[TURN_ORDER, AFTER, BEFORE, KEPT, LEFT],
    ),
    (M::OpeningHandNotOffered, &["103.6b"], &[OWN, FIRST, MANA, DRAIN, LOOK, GONE]),
    (M::SecondSeatOpensFirst, &["103.6"], &[TURN_ORDER]),
    (M::OpeningHandOneAction, &["103.6"], &[AFTER, BEFORE, TURN_ORDER]),
    (M::OpeningHandRevealedAgain, &["103.6b"], &[OWN, FIRST, MANA, DRAIN, LOOK, GONE]),
    (M::OpeningHandUnseen, &["103.6b"], &[OWN, FIRST, MANA, DRAIN, LOOK, GONE]),
];

/// The module each engine point breaks (the 103.6 row's home).
pub const HOMES: &[(M, &str)] = &[
    (M::OpeningHandNotOffered, "gx-core::control::game"),
    (M::SecondSeatOpensFirst, "gx-core::control::game"),
    (M::OpeningHandOneAction, "gx-core::control::game"),
    (M::OpeningHandRevealedAgain, "gx-core::control::game"),
    (M::OpeningHandUnseen, "gx-core::control::game"),
];
