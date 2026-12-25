// group: EngAutopayLone + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_autopay_lone`: the engine points for
//! automatic payment's rule 6, the window of one free source it never poses
//! (CR 601.2g, 605.3a; #6508), and for its rule 3, which takes a life or
//! sacrificing source only when the rest cannot pay without one (#6520), and
//! pays no life when a sacrifice the payment needs anyway covers it (#6533),
//! nor sacrifices a source of its own beside it (#6541), and for the plan that
//! leaves an activation's own tap cost its permanents (#6735). A variant is a one-line wrong branch in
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
    /// Automatic payment pays life although the payment gives up a permanent
    /// in any case and one source that gives up another permanent, for one the
    /// payment spends nothing else of, pays the total without the life (wrong,
    /// CR 605.3a, 601.2g: the life is then needless; #6533).
    LifePaidBesideNeededSacrifice,
    /// Automatic payment sacrifices one of its own sources although the
    /// payment gives up a permanent in any case and one source that gives up
    /// another permanent, for one the payment spends nothing else of, pays the
    /// total without it and without life (wrong, CR 605.3a, 601.2g: the
    /// sacrifice is then needless; #6541).
    SacrificeBesideNeededSacrifice,
    /// Automatic payment taps for mana a permanent the activation's own tap cost
    /// still needs, so the activation is undone (wrong, CR 602.2b, 601.2h).
    AutopayTapsWhatTheCostNeeds,
    /// Automatic payment taps for mana a permanent the spell's own tap cost still
    /// needs, so the cast is undone (wrong, CR 601.2g, 601.2h).
    AutopayTapsWhatASpellNeeds,
    /// Automatic payment plans the rest of a total from the source whose ability
    /// taps another permanent, or from what it taps (wrong, CR 601.2g, 118.10).
    AutopayPlansFromTheTappingSource,
    /// Automatic payment gives an object up for the first type its source makes,
    /// needed or not (wrong, CR 601.2g: the cast is undone).
    AutopaySpendsAnObjectForAnyType,
    /// Automatic payment sacrifices a source the total still needs tapped, for its
    /// own `{T}` or another source's cost (wrong, CR 601.2g, 118.3).
    AutopaySacrificesBeforeTheTap,
    /// Automatic payment asks where its own count misses a payment with a mana ability that costs mana,
    /// though nothing but sources that tap themselves pays (wrong, CR 601.2g, 605.3a; #6991).
    AutopayFilterLeftToItsCount,
    /// Such a payment also takes a counter, or a land that then stays tapped, without asking (wrong,
    /// CR 601.2g, 605.3a; #6991).
    AutopayFilterChangesMoreThanTaps,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AutopayAsksLoneFreeSource, "autopay-asks-lone-free-source"),
    (M::AutopayTakesNeedlessSource, "autopay-takes-needless-source"),
    (
        M::LifePaidBesideNeededSacrifice,
        "autopay-pays-life-a-needed-sacrifice-covers",
    ),
    (
        M::SacrificeBesideNeededSacrifice,
        "autopay-sacrifices-beside-a-needed-sacrifice",
    ),
    (
        M::AutopayTapsWhatTheCostNeeds,
        "autopay-taps-what-the-tap-cost-needs",
    ),
    (
        M::AutopayTapsWhatASpellNeeds,
        "autopay-taps-what-a-spells-tap-cost-needs",
    ),
    (M::AutopayPlansFromTheTappingSource, "autopay-plans-from-the-tapping-source"),
    (M::AutopaySpendsAnObjectForAnyType, "autopay-spends-an-object-for-any-type"),
    (M::AutopaySacrificesBeforeTheTap, "autopay-sacrifices-before-the-tap"),
    (M::AutopayFilterLeftToItsCount, "autopay-filter-left-to-its-count"),
    (M::AutopayFilterChangesMoreThanTaps, "autopay-filter-changes-more-than-taps"),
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
    (
        M::LifePaidBesideNeededSacrifice,
        &["605.3a", "601.2g"],
        &["the-payer-pays-no-life-beside-a-sacrifice-the-payment-needs"],
    ),
    (
        M::SacrificeBesideNeededSacrifice,
        &["605.3a", "601.2g"],
        &["the-payer-sacrifices-no-source-beside-a-sacrifice-the-payment-needs"],
    ),
    (
        M::AutopayTapsWhatTheCostNeeds,
        &["602.2b", "601.2g"],
        &["the-payer-leaves-the-land-its-own-tap-cost-needs"],
    ),
    (
        M::AutopayTapsWhatASpellNeeds,
        &["601.2g", "601.2h"],
        &["the-payer-leaves-the-land-a-spells-tap-cost-needs"],
    ),
    (M::AutopayPlansFromTheTappingSource, &["601.2g", "118.10"], &["the-payer-plans-the-rest-without-the-source-that-taps-another"]),
    (M::AutopaySpendsAnObjectForAnyType, &["601.2g", "605.3a"], &["the-payer-exiles-a-card-for-the-colour-the-cost-needs"]),
    (M::AutopaySacrificesBeforeTheTap, &["601.2g", "118.3"], &["the-payer-taps-a-source-before-it-sacrifices-it", "the-payer-sacrifices-no-creature-another-source-has-to-tap"]),
    (M::AutopayFilterLeftToItsCount, &["601.2g"], &["an-attack-cost-is-paid-through-a-filter-land-beside-an-artifact-that-gives-lands-another-mana-ability"]),
    (M::AutopayFilterChangesMoreThanTaps, &["601.2g"], &["a-land-loses-a-counter-for-mana-only-when-its-player-says-so", "a-land-stays-tapped-for-the-next-turn-only-when-its-player-says-so"]),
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
    (
        M::LifePaidBesideNeededSacrifice,
        "gx-core::control::activate::sacrifice",
    ),
    (
        M::SacrificeBesideNeededSacrifice,
        "gx-core::control::activate::sacrifice",
    ),
    (
        M::AutopayTapsWhatTheCostNeeds,
        "gx-core::control::activate::tap_cost",
    ),
    (
        M::AutopayTapsWhatASpellNeeds,
        "gx-core::control::cast::tap_leg",
    ),
    (M::AutopayPlansFromTheTappingSource, "gx-core::control::cast::autopay::tap_last"),
    (M::AutopaySpendsAnObjectForAnyType, "gx-core::control::activate::chosen"),
    (M::AutopaySacrificesBeforeTheTap, "gx-core::control::activate::sacrifice"),
    (M::AutopayFilterLeftToItsCount, "gx-core::control::activate::sacrifice::judged"),
    (M::AutopayFilterChangesMoreThanTaps, "gx-core::control::activate::sacrifice::judged"),
];
