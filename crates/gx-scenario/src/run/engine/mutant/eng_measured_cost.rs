// group: EngMeasuredCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_measured_cost`: engine points for a
//! spell that costs less by a measure of its caster's permanents (CR 601.2f,
//! 118.7a; `docs/rules/118-costs.md`). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

// Every wrong engine of this group breaks a measured reduction, so the names share it.
#![allow(clippy::enum_variant_names)]

group! {
    EngMeasuredCost;
    /// The measure takes nothing off (CR 601.2f).
    MeasuredReductionIgnored,
    /// Every player's permanents, of any kind, are measured (CR 109.5).
    MeasuredReductionReadsAll,
    /// The greatest value is read as the total, and the total as the greatest
    /// (CR 208.1, 202.3).
    MeasuredReductionSwaps,
    /// Permanents are counted, not the different values among them (CR 105.2,
    /// 201.2, 305.6).
    MeasuredReductionCountsObjects,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MeasuredReductionIgnored, "measured-reduction-ignored"),
    (
        M::MeasuredReductionReadsAll,
        "measured-reduction-reads-every-permanent",
    ),
    (
        M::MeasuredReductionSwaps,
        "measured-reduction-swaps-greatest-and-total",
    ),
    (
        M::MeasuredReductionCountsObjects,
        "measured-reduction-counts-objects",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const MOST: &str = "a-real-spell-costs-less-by-the-greatest-power-you-control";
const TOTAL: &str = "a-real-spell-costs-less-by-the-total-mana-value-of-your-noncreature-artifacts";
const NAMES: &str = "a-real-spell-costs-less-for-each-different-name-among-your-lands";
const COLOURS: &str = "a-real-spell-costs-less-for-each-colour-among-your-permanents";
const DOMAIN: &str = "a-real-spell-costs-two-less-for-each-basic-land-type-you-control";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MeasuredReductionIgnored,
        &["118.7a"],
        &[MOST, TOTAL, NAMES, COLOURS, DOMAIN],
    ),
    (M::MeasuredReductionReadsAll, &["118.7a"], &[MOST, TOTAL]),
    (M::MeasuredReductionSwaps, &["118.7a"], &[MOST, TOTAL]),
    (
        M::MeasuredReductionCountsObjects,
        &["118.7a"],
        &[NAMES, COLOURS, DOMAIN],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::MeasuredReductionIgnored,
        "gx-core::control::cast::affinity::measure",
    ),
    (
        M::MeasuredReductionReadsAll,
        "gx-core::control::cast::affinity::measure",
    ),
    (
        M::MeasuredReductionSwaps,
        "gx-core::control::cast::affinity::measure",
    ),
    (
        M::MeasuredReductionCountsObjects,
        "gx-core::control::cast::affinity::measure",
    ),
];
