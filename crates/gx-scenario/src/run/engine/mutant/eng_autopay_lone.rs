// group: EngAutopayLone + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_autopay_lone`: the engine points for
//! automatic payment's rule 6, the window of one free source it never poses
//! (CR 601.2g, 605.3a; #6508), and for its rule 3, which takes a life or
//! sacrificing source only when the rest cannot pay without one (#6520). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngAutopayLone;
    /// Automatic payment poses a mana window whose one entry is a source of
    /// its own rule 1's shape, once a life source is floated or the rest needs
    /// a source the seat decides (wrong, CR 601.2g, 605.3a: the payer takes it).
    AutopayAsksLoneFreeSource,
    /// Automatic payment takes a life or self-sacrificing source although the
    /// pool and the other sources pay the total without one (wrong, CR 605.3a,
    /// 601.2g: the life or the permanent is then the seat's choice).
    AutopayTakesNeedlessSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AutopayAsksLoneFreeSource, "autopay-asks-lone-free-source"),
    (M::AutopayTakesNeedlessSource, "autopay-takes-needless-source"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AutopayAsksLoneFreeSource,
        &["605.3a", "601.2g"],
        &["the-payer-taps-a-lone-free-land-rather-than-offer-it-alone"],
    ),
    (
        M::AutopayTakesNeedlessSource,
        &["605.3a", "601.2g"],
        &[
            "the-payer-pays-no-life-the-rest-pays-without",
            "the-payer-sacrifices-nothing-the-rest-pays-without",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AutopayAsksLoneFreeSource,
        "gx-core::control::cast::autopay::lone",
    ),
    (
        M::AutopayTakesNeedlessSource,
        "gx-core::control::activate::sacrifice",
    ),
];
