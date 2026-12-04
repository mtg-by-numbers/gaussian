//! `gx-scenario::run::engine::mutant::cgap_costs`: the wrong engines of the
//! compile-gap costs lane: activated costs the compiler newly carries
//! (hybrid and Phyrexian symbols, CR 107.4e, 107.4f, 602.2b).

use super::hooks::Hooks;

group! {
    CgapCosts;
    /// An activated cost's hybrid and Phyrexian symbols are dropped: nothing
    /// is announced and nothing is paid for them (CR 107.4e, 107.4f, 602.2b
    /// broken).
    FlexSymbolDropped,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FlexSymbolDropped,
    &["107.4e", "107.4f"],
    &["a-hybrid-or-phyrexian-symbol-in-an-activated-cost-is-announced"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of this group's wrong engines: each changes a
/// compiled ability row, so no engine snapshot is read.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
