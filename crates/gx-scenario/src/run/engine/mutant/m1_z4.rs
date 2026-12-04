//! `gx-scenario::run::engine::mutant::m1_z4`: the wrong engines of the
//! M1Z-4 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1Z4;
    /// "Unless the host's controller is the monarch" reads "unless some
    /// player is the monarch" (CR 726.2, 726.5): the static applies only
    /// while a monarch exists, whoever it is.
    HostMonarchReadsAnyMonarch,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::HostMonarchReadsAnyMonarch,
    &["726.2", "502.3", "611.3a"],
    &["an-aura-stops-untapping-unless-its-hosts-controller-is-the-monarch"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::HostMonarchReadsAnyMonarch, "gx-view::ce::cond")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
