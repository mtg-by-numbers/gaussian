// group: EngEnterPrice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_enter_price`: engine points for a
//! permanent whose controller pays life or objects as it enters
//! (CR 614.1c, 614.12a, 119.4; `docs/rules/614-616-replacement-prevention.md`).
//! A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

#![allow(clippy::enum_variant_names)]

group! {
    EngEnterPrice;
    /// It is asked whatever the player's life (CR 119.4, 119.8).
    EnterPriceAtAnyLife,
    /// The life paid for another land of the batch still counts (CR 119.4).
    EnterPriceForgetsTheOther,
    /// The life is not lost (CR 119.4).
    EnterPriceNotLost,
    /// Nothing is paid and it enters untapped (CR 614.1c).
    EnterPriceDeclinedUntapped,
    /// The life is paid though the permanent left with its owner (CR 800.4a).
    EnterPriceForOneThatLeft,
    /// What the batch moves already, a land taken for another one too, is offered again (CR 614.13a, 614.13b).
    EnterPriceTakesWhatMoves,
    /// Only a card shown counts, not the permanent of that kind they control (CR 614.1c).
    EnterPriceControlIgnored,
    /// It has its counter though nothing was paid (CR 614.1c).
    EnterPriceEarnsUnpaid,
    /// An object is taken for one though another that enters with it can't be paid without it (CR 614.12b).
    EnterPriceStarvesTheOther,
    /// The token behind one that is not made counts as settled, and is not asked (CR 616.1g).
    UnmadeTokenSettlesTheNext,
    /// The zones of the batch go by the number of players: with three on four seats the battlefield is read as the
    /// command zone, and a token of the fourth card asks nothing and is no card (CR 400.1).
    BatchZonesGoByThePlayers,
    /// Any amount of life paid as it enters is named and not lost (CR 119.4).
    EnterLifeNotLost,
    /// What applies to a loss of life does not apply to the life paid as it enters (CR 616.1g).
    EnterLifeMeetsNothing,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EnterPriceAtAnyLife, "enter-price-asked-at-any-life"),
    (
        M::EnterPriceForgetsTheOther,
        "enter-price-forgets-the-other",
    ),
    (M::EnterPriceNotLost, "enter-price-not-lost"),
    (
        M::EnterPriceDeclinedUntapped,
        "enter-price-declined-untapped",
    ),
    (
        M::EnterPriceForOneThatLeft,
        "enter-price-paid-for-a-permanent-that-left",
    ),
    (M::EnterPriceTakesWhatMoves, "enter-price-takes-what-moves-already"),
    (M::EnterPriceControlIgnored, "enter-price-control-does-not-count"),
    (M::EnterPriceEarnsUnpaid, "enter-price-earns-unpaid"),
    (M::EnterPriceStarvesTheOther, "enter-price-starves-the-other"),
    (M::UnmadeTokenSettlesTheNext, "unmade-token-settles-the-next"),
    (M::BatchZonesGoByThePlayers, "batch-zones-go-by-the-players"),
    (M::EnterLifeNotLost, "enter-life-not-lost"),
    (M::EnterLifeMeetsNothing, "enter-life-meets-nothing"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const ORDINARY: &str = "a-real-land-enters-untapped-for-two-life-or-tapped";
const PLAYERS: &str = "each-player-pays-for-the-real-land-they-put-down";
const TOKEN: &str = "a-token-copy-of-a-real-land-asks-for-its-life";

const ANY_LIFE: &str = "a-real-artifact-makes-tokens-as-large-as-the-life-paid-as-it-entered";
const ANY_LIFE_TWICE: &str = "the-life-paid-for-a-real-artifact-is-lost-twice-and-counted-once";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnterPriceAtAnyLife,
        &["614.12a"],
        &[
            "a-real-land-asks-for-life-only-while-its-player-has-that-much",
            "a-player-who-cannot-lose-life-is-not-asked-by-a-real-land",
        ],
    ),
    (
        M::EnterPriceForgetsTheOther,
        &["614.12a"],
        &["two-real-lands-that-enter-together-are-paid-for-one-after-the-other"],
    ),
    (
        M::EnterPriceNotLost,
        &["614.12a"],
        &[
            ORDINARY,
            PLAYERS,
            TOKEN,
            "the-life-paid-for-a-real-land-is-life-lost",
        ],
    ),
    (
        M::EnterPriceDeclinedUntapped,
        &["614.12a"],
        &[ORDINARY, PLAYERS, "a-real-land-that-asks-for-a-dragon-is-tapped-when-no-card-is-shown", "a-real-artifact-whose-discard-is-declined-goes-to-the-graveyard", "a-real-land-that-asks-to-behold-enters-tapped-when-declined", "a-real-land-that-asks-to-behold-is-tapped-with-nothing-to-behold", "a-real-artifacts-token-copy-is-never-made-when-its-price-is-declined", "a-real-lands-token-copy-is-never-made-when-its-price-cannot-be-paid", "a-real-last-token-is-not-made-when-the-first-took-what-it-asks", "two-real-tokens-are-not-made-when-both-prices-are-declined"],
    ),
    (
        M::EnterPriceForOneThatLeft,
        &["614.12a"],
        &["life-is-not-paid-for-a-land-whose-owner-left-before-it-entered"],
    ),
    (M::EnterPriceTakesWhatMoves, &["614.13a"], &["two-real-lands-that-enter-together-cannot-both-take-the-same-land"]),
    (M::EnterPriceControlIgnored, &["614.12a"], &["a-real-land-that-asks-for-a-dragon-is-untapped-beside-a-permanent-of-that-kind-with-nothing-shown", "a-real-creature-that-asks-for-a-dragon-has-its-counter-for-a-dragon-in-play"]),
    (M::EnterPriceEarnsUnpaid, &["614.12a"], &["a-real-creature-that-asks-for-a-dragon-has-no-counter-for-nothing-shown", "a-real-creature-enters-with-a-counter-for-each-of-no-cards-shown", "a-real-creature-that-returns-a-permanent-as-it-enters-has-none-when-it-returns-nothing"]),
    (M::EnterPriceStarvesTheOther, &["614.12b"], &["two-real-lands-that-enter-together-leave-each-other-the-land-it-needs", "a-real-land-that-takes-two-lands-one-by-one-cannot-take-both-of-the-only-kind-another-needs"]),
    (M::UnmadeTokenSettlesTheNext, &["616.1g"], &["a-real-second-token-still-asks-its-price-when-the-first-is-not-made"]),
    (M::BatchZonesGoByThePlayers, &["400.1"], &["a-real-token-asks-as-it-enters-in-a-game-of-three-players", "a-real-land-is-untapped-beside-the-dragon-its-player-controls-in-a-game-of-three-players", "a-creature-that-left-with-its-owner-is-not-devoured-in-a-game-of-three-players"]),
    (M::EnterLifeNotLost, &["614.12a"], &[ANY_LIFE, ANY_LIFE_TWICE]),
    (M::EnterLifeMeetsNothing, &["614.12a"], &[ANY_LIFE_TWICE]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::EnterPriceAtAnyLife,
        "gx-core::control::replace::entry::price",
    ),
    (
        M::EnterPriceForgetsTheOther,
        "gx-core::control::replace::entry::price",
    ),
    (
        M::EnterPriceNotLost,
        "gx-core::control::replace::entry::price",
    ),
    (
        M::EnterPriceDeclinedUntapped,
        "gx-core::control::replace::entry::price",
    ),
    (
        M::EnterPriceForOneThatLeft,
        "gx-core::control::replace::rebuild",
    ),
    (M::EnterPriceTakesWhatMoves, "gx-core::control::replace::entry::price"),
    (M::EnterPriceControlIgnored, "gx-core::control::replace::entry::price"),
    (M::EnterPriceEarnsUnpaid, "gx-core::control::replace::entry::price"),
    (M::EnterPriceStarvesTheOther, "gx-core::control::replace::entry::price::joint"),
    (M::UnmadeTokenSettlesTheNext, "gx-core::control::replace::entry::turns"),
    (M::BatchZonesGoByThePlayers, "gx-core::control::replace::entry"),
    (M::EnterLifeNotLost, "gx-core::control::replace::entry::price"),
    (M::EnterLifeMeetsNothing, "gx-core::act::entering::retype"),
];
