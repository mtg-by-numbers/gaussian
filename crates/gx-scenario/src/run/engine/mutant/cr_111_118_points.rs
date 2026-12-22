// group: Cr111118Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_111_118_points`: engine points for
//! the cost rules of CR 118 that only a store-rewriting or card-rewriting
//! wrong engine still proved after the earlier batches (#6230). Each variant
//! turns on one `gx_state::mutant` point, a wrong branch where the rule is
//! carried out: the total of `gx-core::cost` (additional costs, increases and
//! reductions, lane by lane); in `gx-core::control::cast`, the no-mana-cost
//! check of the listing, the base of the locked total and the X
//! announcement; in `gx-core::control::activate`, the cost parts, the life
//! payment, the `{T}` of a mana ability a payment activates and the two-way
//! symbol's answer; the stack mana value of `gx-view::chars`. A variant that
//! replaces a fixture of the same mistake keeps that fixture's rows, and its
//! name unless the name misread the mistake as a switch-off. Compiled in a
//! debug build only.

group! {
    Cr111118Points;
    /// An activated ability's cost parts past its mana and `{T}` are not
    /// paid: a life part is dropped (CR 118.1).
    CostPartDropped,
    /// The mana window takes a mana ability's mana without activating it in
    /// full: the source a payment named stays untapped (CR 118.2).
    ManaWindowIgnoresSources,
    /// A cost's life payment is not made (CR 118.3b).
    LifePaymentSkipped,
    /// An announced X of zero is read as one: zero is not a value X takes
    /// (CR 118.4, 107.3).
    ZeroXReadAsOne,
    /// A card with no mana cost reads as {0} and is castable (CR 118.6).
    NoCostCastable,
    /// An additional cost makes a card with no mana cost castable: its
    /// unpayable cost is read as payable once a cost joins it (CR 118.6a).
    UnpayableCastableWithAdditional,
    /// No cost reduction or increase applies to a spell (CR 118.7).
    ModsDropped,
    /// A reduction by generic mana takes coloured pips first (CR 118.7a).
    GenericReducesColour,
    /// A coloured reduction of a colour the cost has no pip of is lost
    /// instead of reducing generic (CR 118.7b).
    ColouredReductionLost,
    /// A coloured reduction's surplus past the pips of its colour is lost
    /// instead of reducing generic (CR 118.7c).
    ColouredSurplusLost,
    /// A colourless reduction's surplus past the `{C}` pips is lost instead
    /// of reducing generic (CR 118.7d).
    ColourlessSurplusLost,
    /// A snow reduction reduces nothing (CR 118.7g).
    SnowReductionLost,
    /// An additional cost is not paid (CR 118.8).
    AdditionalDropped,
    /// An additional cost counts in the spell's mana value (CR 118.8d, 202.4).
    AdditionalInManaValue,
    /// An alternative cost replaces the mana cost in every zone (CR 118.9b).
    AltCostCompulsory,
    /// An alternative cost is the spell's mana value (CR 118.9c).
    AltCostIsManaValue,
    /// The way a hybrid or Phyrexian symbol is paid is read as the other one
    /// the controller was offered (CR 118.13 broken).
    PipChoiceFlipped,
    /// A resolving payment sacrifices its source although another player
    /// controls it (CR 701.21a, 118.3).
    PaymentSacrificesTaken,
    /// An "unless they sacrifice it" payment offers a permanent another
    /// player controls (CR 701.21a, 118.12).
    PaymentPicksTaken,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostPartDropped, "cost-part-dropped"),
    (M::ManaWindowIgnoresSources, "mana-window-ignores-sources"),
    (M::LifePaymentSkipped, "life-payment-skipped"),
    (M::ZeroXReadAsOne, "zero-x-read-as-one"),
    (M::NoCostCastable, "no-cost-castable"),
    (M::UnpayableCastableWithAdditional, "unpayable-castable-with-additional"),
    (M::ModsDropped, "mods-dropped"),
    (M::GenericReducesColour, "generic-reduces-colour"),
    (M::ColouredReductionLost, "coloured-reduction-lost"),
    (M::ColouredSurplusLost, "coloured-surplus-lost"),
    (M::ColourlessSurplusLost, "colourless-surplus-lost"),
    (M::SnowReductionLost, "snow-reduction-lost"),
    (M::AdditionalDropped, "additional-dropped"),
    (M::AdditionalInManaValue, "additional-in-mana-value"),
    (M::AltCostCompulsory, "alt-cost-compulsory"),
    (M::AltCostIsManaValue, "alt-cost-is-mana-value"),
    (M::PipChoiceFlipped, "pip-choice-flipped"),
    (
        M::PaymentSacrificesTaken,
        "payment-sacrifices-taken-source",
    ),
    (M::PaymentPicksTaken, "payment-picks-taken-permanent"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (the rows of the fixtures they replace).
pub const ALL: &[(M, &[&str])] = &[
    (M::CostPartDropped, &["118.1"]),
    (M::ManaWindowIgnoresSources, &["118.2"]),
    (M::LifePaymentSkipped, &["118.3b"]),
    (M::NoCostCastable, &["118.6", "202.1b"]),
    (M::UnpayableCastableWithAdditional, &["118.6a"]),
    (M::ModsDropped, &["118.7", "118.9d"]),
    (M::ColouredReductionLost, &["118.7b"]),
    (M::ColouredSurplusLost, &["118.7c"]),
    (M::ColourlessSurplusLost, &["118.7d"]),
    (M::SnowReductionLost, &["118.7g"]),
    // `an-additional-cost-is-paid-with-the-total` cites 118.2 and 118.4 too:
    // 118.8a is the one id of this row it cites.
    (M::AdditionalDropped, &["118.8", "118.8a", "118.9d"]),
    (M::AdditionalInManaValue, &["118.8d", "202.4"]),
    (M::AltCostCompulsory, &["118.9b"]),
    (M::AltCostIsManaValue, &["118.9c"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ZeroXReadAsOne,
        &["118.4"],
        &["an-x-of-zero-pays-only-the-rest-of-the-cost"],
    ),
    (
        M::GenericReducesColour,
        &["118.7a"],
        &["a-generic-reduction-leaves-coloured-pips"],
    ),
    (
        M::PipChoiceFlipped,
        &["118.13"],
        &["a-hybrid-or-phyrexian-symbol-can-be-paid-in-more-than-one-way"],
    ),
    (
        M::PaymentSacrificesTaken,
        &["701.21a", "118.3"],
        &[
            "a-real-required-payment-does-not-sacrifice-a-source-another-player-took",
            "a-real-optional-payment-does-not-sacrifice-a-source-another-player-took",
        ],
    ),
    (
        M::PaymentPicksTaken,
        &["118.12"],
        &["a-real-payment-does-not-sacrifice-an-artifact-another-player-has-taken"],
    ),
];

/// The module each engine point breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::CostPartDropped, "gx-core::control::activate"),
    (M::ManaWindowIgnoresSources, "gx-core::control::activate"),
    (M::LifePaymentSkipped, "gx-core::control::activate"),
    (M::ZeroXReadAsOne, "gx-core::control::cast"),
    (M::NoCostCastable, "gx-core::control::cast"),
    (M::UnpayableCastableWithAdditional, "gx-core::control::cast"),
    (M::ModsDropped, "gx-core::cost"),
    (M::GenericReducesColour, "gx-core::cost"),
    (M::ColouredReductionLost, "gx-core::cost"),
    (M::ColouredSurplusLost, "gx-core::cost"),
    (M::ColourlessSurplusLost, "gx-core::cost"),
    (M::SnowReductionLost, "gx-core::cost"),
    (M::AdditionalDropped, "gx-core::cost"),
    (M::AdditionalInManaValue, "gx-view::chars"),
    (M::AltCostCompulsory, "gx-core::control::cast"),
    (M::AltCostIsManaValue, "gx-view::chars"),
    (M::PipChoiceFlipped, "gx-core::control::activate"),
    (M::PaymentSacrificesTaken, "gx-core::control::activate"),
    (M::PaymentPicksTaken, "gx-core::control::choose::object"),
];
