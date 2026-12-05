//! `gx-scenario::run::engine::mutant::m1p_permit`: the wrong engines of the
//! M1P-4 lane (CR 401.5, 601.3, 118.9, 305.2). Both are engine points: a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`,
//! turned on for each engine call (docs/hld/16-scenarios.md, "Engine points").

use super::hooks::Hooks;

group! {
    M1pPermit;
    /// The seat that may look at the top card of its library shows it to every
    /// seat, not that seat alone (CR 401.5). Engine point
    /// `permit-top-looked-by-all` in `gx-core::control::cast::origin::top_permit`.
    TopLookedByAll,
    /// The top card of the library is offered for a cast whatever the
    /// permission's filter says of it (CR 601.3). Engine point
    /// `permit-top-ignores-filter` in `gx-core::control::cast::origin::top_permit`.
    TopIgnoresFilter,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TopLookedByAll, "permit-top-looked-by-all"),
    (M::TopIgnoresFilter, "permit-top-ignores-filter"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TopLookedByAll,
        &["401.5"],
        &["look-at-the-top-card-of-your-library"],
    ),
    (
        M::TopIgnoresFilter,
        &["601.3"],
        &["cast-creatures-from-the-top-of-your-library"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TopLookedByAll, "gx-core::control::cast::origin"),
    (M::TopIgnoresFilter, "gx-core::control::cast::origin"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
