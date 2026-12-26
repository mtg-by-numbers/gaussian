// group: EngAutopay + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_autopay`: the engine points of automatic payment
//! (CR 601.2g, 601.2h, 605.3a, 119.4): that it carries out the plan of the payment search, and which
//! plans it leaves to the player. A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.
#![allow(clippy::enum_variant_names)]

group! {
    EngAutopay;
    /// Automatic payment pays with sources that only tap and asks for all the rest (wrong,
    /// CR 601.2g, 605.3a: the option pays what a plan pays).
    AutopayPlansNothing,
    /// Automatic payment uses a source that the payment can do without (wrong, CR 605.3a, 601.2g:
    /// to activate that ability is the player's choice; #7454).
    AutopayTakesNeedlessSource,
    /// Automatic payment also discards a card, takes a counter, or uses a land that then stays
    /// tapped, without asking (wrong, CR 601.2g, 605.3a).
    AutopayTakesAnything,
    /// Automatic payment spends the last point of life without asking (wrong, CR 119.4, 704.5a).
    AutopaySpendsTheLastLife,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AutopayPlansNothing, "autopay-plans-nothing"),
    (
        M::AutopayTakesNeedlessSource,
        "autopay-takes-needless-source",
    ),
    (M::AutopayTakesAnything, "autopay-takes-anything"),
    (M::AutopaySpendsTheLastLife, "autopay-spends-the-last-life"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AutopayPlansNothing,
        &["601.2g"],
        &[
            "an-attack-cost-is-paid-through-a-filter-land-beside-an-artifact-that-gives-lands-another-mana-ability",
        ],
    ),
    (
        M::AutopayTakesNeedlessSource,
        &["605.3a", "601.2g"],
        &["automatic-payment-taps-no-source-that-the-payment-does-not-need"],
    ),
    (
        M::AutopayTakesAnything,
        &["601.2g"],
        &[
            "the-payer-pays-no-life-the-rest-pays-without",
            "the-payer-sacrifices-nothing-the-rest-pays-without",
        ],
    ),
    (
        M::AutopaySpendsTheLastLife,
        &["601.2g", "119.4"],
        &["the-payer-leaves-the-last-life-to-the-player"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AutopayPlansNothing, "gx-core::control::pay::auto"),
    (M::AutopayTakesNeedlessSource, "gx-core::control::pay::auto"),
    (M::AutopayTakesAnything, "gx-core::control::pay::auto"),
    (M::AutopaySpendsTheLastLife, "gx-core::control::pay::auto"),
];
