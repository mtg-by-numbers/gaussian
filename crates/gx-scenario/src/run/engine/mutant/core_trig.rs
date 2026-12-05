//! `gx-scenario::run::engine::mutant::core_trig`: the wrong engines of the
//! CORE-5 lane. Seam stub (CORE-1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    CoreTrig;
    /// One more keyword counter of a kind already on the object keeps the
    /// cell's old timestamp instead of restamping every counter of that kind
    /// (CR 613.7c). Engine point `keyword-counter-keeps-stamp` in
    /// `gx-state::event::emit::counters`.
    KeywordCounterKeepsStamp,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::KeywordCounterKeepsStamp, "keyword-counter-keeps-stamp")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::KeywordCounterKeepsStamp,
    &["613.7c"],
    &["a-new-keyword-counter-restamps-the-old-ones"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::KeywordCounterKeepsStamp,
    "gx-state::event::emit::counters",
)];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
