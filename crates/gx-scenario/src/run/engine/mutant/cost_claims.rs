// group: CostClaims + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cost_claims`: wrong engines of two mana abilities whose
//! costs want the same object (CR 118.3, 118.10, 601.2g-h; #6653): one creature or card pays for
//! both, or what one cost used is no longer there for another that could still take it. There is
//! one for each pair of kinds of cost: sacrifice, tap, discard, exile from the graveyard or a hand,
//! forage, and each of the first four in an ability that costs mana too. `tests/cost_claims.rs`
//! runs them with the permanents in every order.

group! {
    CostClaims;
    /// One creature is sacrificed for two mana abilities, so a cast only two could pay is listed
    /// (wrong, CR 118.10).
    TwoSacrificeCostsTakeOne,
    /// One creature is tapped for two mana abilities, so a cast only two could pay is listed
    /// (wrong, CR 118.3, 118.10).
    TwoTapCostsTakeOne,
    /// One hand card is discarded or exiled for two mana abilities, so a cast only two could pay
    /// is listed (wrong, CR 118.10).
    TwoDiscardCostsTakeOne,
    /// One graveyard card is exiled for two mana abilities, so a cast only two could pay is
    /// listed (wrong, CR 118.10).
    TwoExileCostsTakeOne,
    /// A mana ability that costs mana too takes an object another one's cost took, so a cast only
    /// two objects could pay is listed (wrong, CR 118.10).
    CostWithManaTakesWhatIsTaken,
    /// A cost taps a permanent that is tapped already (wrong, CR 118.3).
    TapCostTakesATappedPermanent,
    /// A tapped permanent can't be sacrificed for a cost (wrong, CR 701.21a: nothing asks for an
    /// untapped one).
    SacrificeCostNeedsAnUntappedOne,
    /// A card discarded for a cost is exiled, so no other cost finds it in the graveyard (wrong,
    /// CR 701.9a).
    DiscardCostExilesTheCard,
    /// A permanent sacrificed for a cost is exiled, so no other cost finds it in the graveyard
    /// (wrong, CR 701.21a).
    SacrificeCostExilesThePermanent,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TwoSacrificeCostsTakeOne, "two-sacrifice-costs-take-one"),
    (M::TwoTapCostsTakeOne, "two-tap-costs-take-one"),
    (M::TwoDiscardCostsTakeOne, "two-discard-costs-take-one"),
    (M::TwoExileCostsTakeOne, "two-exile-costs-take-one"),
    (
        M::CostWithManaTakesWhatIsTaken,
        "cost-with-mana-takes-what-is-taken",
    ),
    (
        M::TapCostTakesATappedPermanent,
        "tap-cost-takes-a-tapped-permanent",
    ),
    (
        M::SacrificeCostNeedsAnUntappedOne,
        "sacrifice-cost-needs-an-untapped-one",
    ),
    (M::DiscardCostExilesTheCard, "discard-cost-exiles-the-card"),
    (
        M::SacrificeCostExilesThePermanent,
        "sacrifice-cost-exiles-the-permanent",
    ),
];

pub const ALL: &[(M, &[&str])] = &[];

const SACRIFICES: &str = "two-abilities-that-each-sacrifice-a-creature-share-the-only-one-once";
const TAPS: &str = "two-abilities-that-each-tap-a-creature-share-the-only-one-once";
const DISCARDS: &str = "two-abilities-that-each-discard-a-card-share-the-only-one-once";
const EXILES: &str = "two-abilities-that-each-exile-a-graveyard-card-share-the-only-one-once";
const TAP_THEN_SACRIFICE: &str =
    "one-creature-is-tapped-for-one-ability-and-then-sacrificed-for-another";
const DISCARD_THEN_EXILE: &str = "a-discarded-card-is-then-exiled-for-another-ability-once";
const SACRIFICE_THEN_EXILE: &str = "a-sacrificed-creature-is-then-exiled-for-another-ability-once";
const MANA_AND_SACRIFICE: &str =
    "an-ability-that-costs-mana-and-a-sacrifice-shares-the-only-creature-once";
const MANA_AND_TAP: &str = "an-ability-that-costs-mana-and-a-tap-shares-the-only-creature-once";
const MANA_AND_DISCARD: &str = "an-ability-that-costs-mana-and-a-discard-shares-the-only-card-once";
const MANA_AND_EXILE: &str =
    "an-ability-that-costs-mana-and-an-exile-shares-the-only-graveyard-card-once";
const MANA_AND_SACRIFICE_TWICE: &str =
    "two-abilities-that-each-cost-mana-and-a-sacrifice-share-the-only-creature-once";
const MANA_AND_TAP_TWICE: &str =
    "two-abilities-that-each-cost-mana-and-a-tap-share-the-only-creature-once";
const MANA_AND_DISCARD_TWICE: &str =
    "two-abilities-that-each-cost-mana-and-a-discard-share-the-only-card-once";
const MANA_AND_EXILE_TWICE: &str =
    "two-abilities-that-each-cost-mana-and-an-exile-share-the-only-graveyard-card-once";
const MANA_TAP_AND_SACRIFICE: &str =
    "an-ability-that-costs-mana-a-tap-and-a-sacrifice-shares-the-only-creature-once";
const MANA_TAP_AND_SACRIFICE_TWICE: &str =
    "two-abilities-that-each-cost-mana-a-tap-and-a-sacrifice-share-the-only-creature-once";
const HAND_EXILE_AND_DISCARD: &str = "an-exile-from-a-hand-and-a-discard-share-the-only-card-once";
const HAND_EXILES: &str = "two-abilities-that-each-exile-a-card-from-a-hand-share-the-only-one-once";
const FORAGE_AND_SACRIFICE: &str = "a-forage-and-a-sacrifice-share-the-only-food-once";
const FORAGE_AND_EXILE: &str = "a-forage-and-an-exile-share-three-graveyard-cards-once";
const FORAGES: &str = "two-forages-share-three-graveyard-cards-once";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TwoSacrificeCostsTakeOne,
        &["601.2h", "118.10"],
        &[
            SACRIFICES,
            MANA_TAP_AND_SACRIFICE,
            MANA_TAP_AND_SACRIFICE_TWICE,
            FORAGE_AND_SACRIFICE,
        ],
    ),
    (M::TwoTapCostsTakeOne, &["601.2h", "118.10"], &[TAPS]),
    (
        M::TwoDiscardCostsTakeOne,
        &["601.2h", "118.10"],
        &[
            DISCARDS,
            MANA_AND_DISCARD_TWICE,
            HAND_EXILE_AND_DISCARD,
            HAND_EXILES,
        ],
    ),
    (
        M::TwoExileCostsTakeOne,
        &["601.2h", "118.10"],
        &[EXILES, MANA_AND_EXILE_TWICE, FORAGE_AND_EXILE, FORAGES],
    ),
    (
        M::CostWithManaTakesWhatIsTaken,
        &["601.2h", "118.10"],
        &[
            MANA_AND_SACRIFICE,
            MANA_AND_DISCARD,
            MANA_AND_EXILE,
            MANA_AND_SACRIFICE_TWICE,
            MANA_AND_DISCARD_TWICE,
            MANA_AND_EXILE_TWICE,
            MANA_TAP_AND_SACRIFICE,
            MANA_TAP_AND_SACRIFICE_TWICE,
        ],
    ),
    (
        M::TapCostTakesATappedPermanent,
        &["118.3"],
        &[TAPS, TAP_THEN_SACRIFICE, MANA_AND_TAP, MANA_AND_TAP_TWICE],
    ),
    (
        M::SacrificeCostNeedsAnUntappedOne,
        &["601.2h"],
        &[TAP_THEN_SACRIFICE],
    ),
    (
        M::DiscardCostExilesTheCard,
        &["601.2h"],
        &[DISCARD_THEN_EXILE],
    ),
    (
        M::SacrificeCostExilesThePermanent,
        &["601.2h"],
        &[SACRIFICE_THEN_EXILE],
    ),
];

const LEGS: &str = "gx-core::control::activate::potential::legs";
const PICK: &str = "gx-core::control::activate::costs::pick";

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TwoSacrificeCostsTakeOne, LEGS),
    (M::TwoTapCostsTakeOne, LEGS),
    (M::TwoDiscardCostsTakeOne, LEGS),
    (M::TwoExileCostsTakeOne, LEGS),
    (M::CostWithManaTakesWhatIsTaken, LEGS),
    (M::TapCostTakesATappedPermanent, PICK),
    (M::SacrificeCostNeedsAnUntappedOne, PICK),
    (
        M::DiscardCostExilesTheCard,
        "gx-core::control::activate::costs",
    ),
    (
        M::SacrificeCostExilesThePermanent,
        "gx-core::control::activate::costs::moved",
    ),
];
