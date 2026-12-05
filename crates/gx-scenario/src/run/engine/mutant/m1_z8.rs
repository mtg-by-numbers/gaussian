//! `gx-scenario::run::engine::mutant::m1_z8`: the wrong engines of the M1Z-8
//! lane. The step window of a trigger ("when this enters during the declare
//! attackers step", CR 603.4, 500.1) is the event-time condition `cond::STEP`;
//! the engine reads it where `program::flow` builds a trigger's at-event
//! condition (`Mutation::intervening_kind`, in `mutant/flow.rs`).

use super::hooks::Hooks;

group! {
    M1Z8;
    /// The trigger's step window is never checked: its event-time condition
    /// reads true in every step, so "enters during the declare attackers
    /// step" triggers whenever the object enters (CR 603.4, 500.1 broken).
    WindowNotChecked,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::WindowNotChecked,
    &["603.4"],
    &["a-trigger-on-entering-fires-only-in-the-declare-attackers-step"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
