//! `gx-scenario::run::engine::mutant::m1_t12`: the wrong engines of the
//! M1T-12 chunk. The lane adds its variants, `ALL` and `SCOPED` rows, `HOMES`
//! rows and [`Hooks`] methods here, and its snapshot needs in [`plan`]; no
//! other file under `mutant/` changes but the group's `groups.rs` marks.
//!
//! `DamageFromTriggerSource` is an engine point (docs/hld/16-scenarios.md,
//! "Engine points"): a one-line wrong branch in `gx-core::exec::damage`.

use super::hooks::Hooks;

group! {
    M1T12;
    /// `DEAL_DAMAGE` takes the trigger's own source for the damage source,
    /// not the object its operand names, so an event subject's lifelink never
    /// applies (CR 120.3, 120.3f, 603.2).
    DamageFromTriggerSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DamageFromTriggerSource, "damage-from-trigger-source")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DamageFromTriggerSource,
    &["120.3f"],
    &[
        "an-enters-trigger-damage-comes-from-the-entering-creature",
        "an-enters-trigger-damage-uses-the-departed-creatures-last-known-power",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::DamageFromTriggerSource, "gx-core::exec::damage")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
