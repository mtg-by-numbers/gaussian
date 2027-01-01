//! `gx-scenario::run::engine::mutant::m1p_addcost`: the wrong engines of the
//! M1P-13a lane (CR 601.2b, 118.8). Each is an engine point: a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`, turned on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in
//! a debug build only. To add one: a variant, a `POINTS` row, a `SCOPED`
//! row, a `HOMES` row and the `on(..)` call site.

use super::hooks::Hooks;

group! {
    M1pAddcost;
    /// A required cost paid one way of two ("sacrifice a creature or pay
    /// {3}{B}") skips its mana when the caster chose it (CR 118.8). Engine
    /// point `cost-choice-mana-unpaid`.
    CostChoiceManaUnpaid,
    /// An optional cost that makes the spell cheaper is paid, and the price stays (CR 601.2f). Engine point
    /// `paid-option-cuts-nothing`.
    PaidOptionCutsNothing,
    /// The caster may decline an optional cost though only the lower price can be paid (CR 601.2b, 601.2f).
    /// Engine point `whole-price-not-asked-beside-the-cut`.
    WholePriceNotAsked,
    /// An optional cost that is paid any number of times is paid once at most (CR 601.2b). Engine point
    /// `optional-cost-paid-once-at-most`.
    PaidOnceAtMost,
    /// A number of times that leaves no X with a legal target is offered (CR 107.3a, 601.2c). Engine point
    /// `cut-leaves-no-x-with-a-target`.
    NoXWithATarget,
    /// The commander tax is added once the price is reduced, so nothing is taken off it (CR 601.2f, 903.8).
    /// Engine point `command-tax-past-the-reduction`.
    TaxPastTheReduction,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CostChoiceManaUnpaid, "cost-choice-mana-unpaid"),
    (M::PaidOptionCutsNothing, "paid-option-cuts-nothing"),
    (
        M::WholePriceNotAsked,
        "whole-price-not-asked-beside-the-cut",
    ),
    (M::PaidOnceAtMost, "optional-cost-paid-once-at-most"),
    (M::NoXWithATarget, "cut-leaves-no-x-with-a-target"),
    (M::TaxPastTheReduction, "command-tax-past-the-reduction"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CostChoiceManaUnpaid,
        &["601.2b"],
        &["an-additional-cost-choice-is-paid-at-casting"],
    ),
    (
        M::PaidOptionCutsNothing,
        &["601.2f"],
        &["a-real-artifact-is-given-up-for-less-mana"],
    ),
    (
        M::WholePriceNotAsked,
        &["601.2f"],
        &["a-real-creature-is-castable-only-where-its-bargain-makes-it-cheaper"],
    ),
    (
        M::PaidOnceAtMost,
        &["601.2f"],
        &["a-real-creature-is-castable-only-with-enough-creatures-to-give-up"],
    ),
    (
        M::NoXWithATarget,
        &["601.2f"],
        &["a-real-instant-with-an-x-is-paid-with-white-cards-of-the-hand"],
    ),
    (
        M::TaxPastTheReduction,
        &["601.2f"],
        &[
            "a-real-commander-is-cheaper-by-its-tax-too",
            "a-real-commander-that-counts-power-is-cheaper-by-its-tax-too",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::CostChoiceManaUnpaid,
        "gx-core::control::cast::required_cost",
    ),
    (M::PaidOptionCutsNothing, "gx-core::control::cast::origin"),
    (
        M::WholePriceNotAsked,
        "gx-core::control::cast::required_cost",
    ),
    (M::PaidOnceAtMost, "gx-core::control::cast::required_cost"),
    (M::NoXWithATarget, "gx-core::control::cast::required_cost"),
    (
        M::TaxPastTheReduction,
        "gx-core::control::cast::castable",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
