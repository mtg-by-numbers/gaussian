//! `gx-scenario::run::engine::mutant::m1_t5`: the wrong engines of the
//! M1T-5 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.
//!
//! Its wrong engine is an engine point: a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine
//! points"). Debug builds only.

use super::hooks::Hooks;

group! {
    M1T5;
    /// `TARGET_SHARE` of target `i` reads the share of target `i ^ 1`: the
    /// divided damage lands swapped between the targets (CR 601.2d). Engine
    /// point `divided-shares-swapped` in `gx-core::exec::choice`.
    DividedSharesSwapped,
    /// A divided spell whose amount is read as it is cast (the greatest power
    /// among its caster's creatures) lets more targets be chosen than that
    /// amount, though each takes at least 1 (CR 601.2d). Engine point
    /// `divide-read-uncapped` in `gx-core::control::cast::divide`.
    DivideReadUncapped,
    /// An activated ability that divides an amount never writes the shares it
    /// is answered, so each target is dealt 0 (CR 601.2d, 602.2b). Engine point `activate-share-dropped` in
    /// `gx-core::control::activate::divide`.
    ActivateShareDropped,
    /// An activated ability's share may be 0, though each target takes at
    /// least 1 (CR 601.2d). Engine point `activate-share-may-be-zero` in
    /// `gx-core::control::activate::divide`.
    ActivateShareMayBeZero,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DividedSharesSwapped, "divided-shares-swapped"),
    (M::DivideReadUncapped, "divide-read-uncapped"),
    (M::ActivateShareDropped, "activate-share-dropped"),
    (M::ActivateShareMayBeZero, "activate-share-may-be-zero"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DividedSharesSwapped,
        &["601.2d"],
        &[
            "an-activated-divided-damage-gives-each-chosen-target-its-share",
            "an-activated-divided-damage-keeps-the-other-shares-when-a-target-is-gone",
            "a-real-divided-damage-gives-each-target-its-share",
            "a-real-divided-damage-among-any-number-of-targets-deals-each-of-six-its-share",
        ],
    ),
    (
        M::DivideReadUncapped,
        &["601.2c"],
        &["a-real-divided-damage-among-any-number-of-targets-stops-at-the-amount"],
    ),
    (
        M::ActivateShareDropped,
        &["602.2b"],
        &["an-activated-divided-damage-with-one-target-gives-it-the-whole-amount"],
    ),
    (
        M::ActivateShareMayBeZero,
        &["602.2b"],
        &["an-activated-divided-damage-gives-each-target-at-least-one"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DividedSharesSwapped, "gx-core::exec::choice"),
    (M::DivideReadUncapped, "gx-core::control::cast::divide"),
    (M::ActivateShareDropped, "gx-core::control::activate::divide"),
    (M::ActivateShareMayBeZero, "gx-core::control::activate::divide"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
