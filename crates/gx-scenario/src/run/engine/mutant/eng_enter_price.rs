// group: EngEnterPrice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_enter_price`: engine points for a
//! permanent whose controller may pay life as it enters, or has it enter tapped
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
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const ORDINARY: &str = "a-real-land-enters-untapped-for-two-life-or-tapped";
const PLAYERS: &str = "each-player-pays-for-the-real-land-they-put-down";
const TOKEN: &str = "a-token-copy-of-a-real-land-asks-for-its-life";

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
        &[ORDINARY, PLAYERS],
    ),
    (
        M::EnterPriceForOneThatLeft,
        &["614.12a"],
        &["life-is-not-paid-for-a-land-whose-owner-left-before-it-entered"],
    ),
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
];
