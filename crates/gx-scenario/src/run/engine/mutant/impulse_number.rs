// group: ImpulseNumber + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::impulse_number`: the wrong engines of
//! an impulse exile whose number is computed (CR 107.1b, 508.6, 406.1). An
//! engine point is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only. The end of the window has its own wrong engines
//! (`m1p_impulse::ImpulseWindowOutlives`).

group! {
    ImpulseNumber;
    /// The number of the opponents attacked this turn is the number of
    /// attackers: the tally adds a seat's bit for each creature (CR 508.6).
    ImpulseCountsAttackers,
    /// A count below zero is read as an unsigned number: a power of -1 exiles
    /// the whole library (CR 107.1b).
    ImpulseNegativeTakesAll,
    /// The exile leaves no cards in the set a later instruction reads, so a delayed trigger that
    /// holds "those cards" holds none and deals nothing (CR 608.2c, 603.7c).
    ResultLeftEmpty,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ImpulseCountsAttackers, "impulse-counts-attackers"),
    (M::ImpulseNegativeTakesAll, "impulse-negative-takes-all"),
    (M::ResultLeftEmpty, "impulse-result-left-empty"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ImpulseCountsAttackers,
        &["406.1", "508.6"],
        &["an-impulse-exile-counts-the-opponents-attacked"],
    ),
    (
        M::ImpulseNegativeTakesAll,
        &["406.1"],
        &["an-impulse-exile-of-a-negative-number-exiles-nothing"],
    ),
    (
        M::ResultLeftEmpty,
        &["603.7c"],
        &["a-delayed-trigger-counts-the-exiled-cards-still-exiled"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ImpulseCountsAttackers, "gx-core::act::tally"),
    (M::ImpulseNegativeTakesAll, "gx-core::exec::m1p_impulse"),
    (M::ResultLeftEmpty, "gx-core::exec::m1p_impulse"),
];
