// group: KwParts1 + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::kw_parts_1`: wrong engines for the blight and forage
//! cost legs (CR 701.68a, 701.61a; #5223). Each variant turns on a cold
//! `gx_state::mutant::on` point in `gx-core`'s activation cost stage. Compiled in a debug build
//! only.

group! {
    KwParts1;
    /// A blight cost puts no counter on its creature (CR 701.68a).
    BlightNoCounters,
    /// A blight cost may take a creature an opponent controls (CR 701.68a).
    BlightOpponents,
    /// A blight is payable, and so a choice, with no creature to take the counters
    /// (CR 701.68b).
    BlightNoCreatureNeeded,
    /// A forage cost is payable only by sacrificing a Food: three graveyard
    /// cards are not enough (CR 701.61a).
    ForageSacrificeOnly,
    /// A forage cost offers a Food after a card is exiled, mixing its two ways
    /// (CR 701.61a).
    ForageMixesWays,
    /// A spell's blight cost asks for one creature per counter: blight 2 is two
    /// picks (CR 701.68a).
    CastBlightPickPerCounter,
    /// A spell's blight cost puts one counter whatever its count (CR 701.68a).
    CastBlightOneCounter,
    /// A spell's forage cost offers a Food after a card is exiled, mixing its two ways
    /// (CR 701.61a).
    CastForageMixesWays,
    CastForageOpenAfterAChoice,
    /// A spell's forage cost is payable only by sacrificing a Food (CR 701.61a).
    CastForageSacrificeOnly,
    /// A spell's forage cost offers graveyard cards when there are fewer than three
    /// (CR 701.61a).
    CastForageOffersShortCards,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BlightNoCounters, "blight-cost-no-counters"),
    (M::BlightOpponents, "blight-opponents-creatures"),
    (M::BlightNoCreatureNeeded, "blight-no-creature-needed"),
    (M::ForageSacrificeOnly, "forage-cost-sacrifice-only"),
    (M::ForageMixesWays, "forage-mixes-ways"),
    (M::CastBlightPickPerCounter, "cast-blight-pick-per-counter"),
    (M::CastBlightOneCounter, "cast-blight-one-counter"),
    (M::CastForageMixesWays, "cast-forage-mixes-ways"),
    (M::CastForageOpenAfterAChoice, "cast-forage-open-after-a-choice"),
    (M::CastForageSacrificeOnly, "cast-forage-sacrifice-only"),
    (M::CastForageOffersShortCards, "cast-forage-offers-short-cards"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BlightNoCounters,
        &["701.68a"],
        &["a-real-blight-cost-puts-a-counter-on-a-creature-you-choose-never-an-opponents"],
    ),
    (
        M::BlightOpponents,
        &["701.68a"],
        &["a-real-blight-cost-puts-a-counter-on-a-creature-you-choose-never-an-opponents"],
    ),
    (
        M::BlightNoCreatureNeeded,
        &["701.68b"],
        &["a-real-blight-cost-is-not-payable-without-a-creature-you-control"],
    ),
    (
        M::ForageSacrificeOnly,
        &["701.61a"],
        &["a-real-forage-cost-exiles-exactly-three-cards-when-there-is-no-food"],
    ),
    (
        M::ForageSacrificeOnly,
        &["701.61"],
        &["a-real-forage-cost-exiles-exactly-three-cards-when-there-is-no-food"],
    ),
    (
        M::ForageMixesWays,
        &["701.61a"],
        &["a-real-forage-cost-exiles-three-graveyard-cards-and-offers-no-food-after-the-first"],
    ),
    (
        M::CastBlightPickPerCounter,
        &["701.68a"],
        &["a-real-blight-two-or-pay-puts-two-counters-on-one-creature-or-takes-the-mana"],
    ),
    (
        M::CastBlightOneCounter,
        &["701.68a"],
        &["a-real-blight-two-or-pay-puts-two-counters-on-one-creature-or-takes-the-mana"],
    ),
    (
        M::CastForageMixesWays,
        &["701.61a"],
        &["a-real-forage-or-pay-exiles-three-graveyard-cards-and-offers-no-food-after-the-first"],
    ),
    (
        M::CastForageOpenAfterAChoice,
        &["701.61a"],
        &["a-real-forage-is-paid-with-a-food-that-either-of-two-effects-exiles"],
    ),
    (
        M::CastForageSacrificeOnly,
        &["701.61a"],
        &["a-real-forage-or-pay-exiles-three-cards-when-there-is-no-food"],
    ),
    (
        M::CastForageOffersShortCards,
        &["701.61a"],
        &["a-real-forage-or-pay-sacrifices-a-food-and-offers-no-short-graveyard"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlightNoCounters, "gx-core::control::activate::costs"),
    (M::BlightOpponents, "gx-core::control::activate::costs"),
    (M::BlightNoCreatureNeeded, "gx-core::control::activate::costs"),
    (M::ForageSacrificeOnly, "gx-core::control::activate::costs"),
    (M::ForageMixesWays, "gx-core::control::activate::costs"),
    (M::CastBlightPickPerCounter, "gx-core::control::cast::blight_leg"),
    (M::CastBlightOneCounter, "gx-core::control::cast::blight_leg"),
    (M::CastForageMixesWays, "gx-core::control::cast::forage_leg"),
    (M::CastForageOpenAfterAChoice, "gx-core::control::cast::forage_leg"),
    (M::CastForageSacrificeOnly, "gx-core::control::cast::forage_leg"),
    (M::CastForageOffersShortCards, "gx-core::control::cast::forage_leg"),
];
