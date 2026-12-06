//! `gx-scenario::run::engine::mutant::m1_z5`: the wrong engines of the
//! M1Z-5 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1Z5;
    /// A static of the cards exiled with its source reads the first card
    /// exiled, not the last: the linked card in exile with the least timestamp
    /// is taken instead of the greatest (CR 607.2a, 613.7). One line in
    /// `gx-view::ce::linked`, behind `gx_state::mutant::on("name")` (debug
    /// builds only).
    LinkedFirstNotLast,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::LinkedFirstNotLast, "linked-first-not-last")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::LinkedFirstNotLast,
    &["607.2a"],
    &["the-last-card-exiled-with-it-wins"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::LinkedFirstNotLast, "gx-view::ce::linked")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
