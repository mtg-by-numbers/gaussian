//! `gx-scenario::run::engine::mutant::rules_scn_118_307b`: engine points for the
//! second rules chunk of CR 118 to 307 (a coloured mana symbol of a cost, a
//! subtype choice). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    RulesScn118b;
    /// A coloured symbol of a mana cost is paid by any mana, whatever its
    /// type (CR 202.1a broken).
    TypedPipPaidByAnyMana,
    /// A "choose a creature type" offers every subtype, a land type
    /// included (CR 205.3e broken).
    TypeChoiceOffersAnySubtype,
    /// A sacrifice cost leaves its object on the battlefield so one payment
    /// can pay a second cost (CR 118.10 broken).
    SacrificeCostLeavesObject,
    /// A sacrifice payment modified by a replacement effect is treated as
    /// unpaid and rolls back the activation (CR 118.11 broken).
    ModifiedPaymentUnpaid,
    /// A cost whose event a replacement effect replaces by nothing counts as
    /// unpaid, so its object is asked for again (CR 118.11 broken).
    ReplacedByNothingUnpaid,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TypedPipPaidByAnyMana, "typed-pip-paid-by-any-mana"),
    (M::TypeChoiceOffersAnySubtype, "type-choice-offers-any-subtype"),
    (M::SacrificeCostLeavesObject, "sacrifice-cost-leaves-object"),
    (M::ModifiedPaymentUnpaid, "modified-payment-unpaid"),
    (
        M::ReplacedByNothingUnpaid,
        "payment-replaced-by-nothing-unpaid",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TypedPipPaidByAnyMana,
        &["202.1a"],
        &["a-coloured-pip-needs-mana-of-its-colour"],
    ),
    (
        M::TypedPipPaidByAnyMana,
        &["107.4a", "107.4"],
        &[
            "a-coloured-symbol-needs-its-colour",
            "mana-symbols-are-paid-by-their-own-kind-of-mana",
        ],
    ),
    (
        M::TypeChoiceOffersAnySubtype,
        &["205.3e"],
        &["a-subtype-choice-offers-only-subtypes-of-the-right-kind"],
    ),
    (
        M::SacrificeCostLeavesObject,
        &["118.10"],
        &["one-creature-cannot-pay-two-sacrifice-costs"],
    ),
    (
        M::ModifiedPaymentUnpaid,
        &["118.11"],
        &[
            "a-sacrifice-replaced-by-exile-still-pays-the-cost",
            "a-sacrifice-exiled-instead-by-a-counter-still-pays",
        ],
    ),
    (
        M::ReplacedByNothingUnpaid,
        &["118.11"],
        &[
            "a-mana-ability-whose-sacrifice-is-replaced-by-nothing-still-gives-its-mana",
            "a-mana-ability-that-sacrifices-another-goblin-replaced-by-nothing-still-gives-its-mana",
            "a-cost-that-sacrifices-every-land-replaced-by-nothing-is-paid",
            "a-cost-that-discards-the-hand-replaced-by-nothing-is-paid",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TypedPipPaidByAnyMana, "gx-core::mana"),
    (M::TypeChoiceOffersAnySubtype, "gx-core::control::choose"),
    (M::SacrificeCostLeavesObject, "gx-core::control::activate::costs"),
    (M::ModifiedPaymentUnpaid, "gx-core::control::activate::costs"),
    (M::ReplacedByNothingUnpaid, "gx-core::control::activate::costs"),
];
