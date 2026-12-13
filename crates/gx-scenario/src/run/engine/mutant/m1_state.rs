//! `gx-scenario::run::engine::mutant::m1_state`: the wrong engines of the
//! CHUNK-m1state lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1State;
    /// A state trigger pends again while its ability is still on the stack
    /// (wrong, CR 603.8).
    StateRepends,
    /// A payment that moves its own source is made although the source left
    /// the battlefield (wrong, CR 400.7).
    MovesGoneSource,
    /// A state trigger over a count of permanents counts its own source:
    /// "when you control no other creatures" never holds while the source is
    /// in play (wrong, CR 603.8, 109.2).
    StateCountKeepsSource,
    /// A state trigger is checked only when a player would get priority, not
    /// after each batch: a state that lasts between two batches of one
    /// resolution is never heard (wrong, CR 603.8).
    StateAtPriorityOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::StateRepends, "state-trigger-repends"),
    (M::MovesGoneSource, "pay-moves-gone-source"),
    (M::StateAtPriorityOnly, "state-trigger-only-at-priority"),
];

/// The `gx_compile::toggle` name of the wrong compile (`cr_compile`'s
/// `compile_toggle`).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::StateCountKeepsSource => Some("state-count-keeps-source"),
        M::StateRepends | M::MovesGoneSource | M::StateAtPriorityOnly => None,
    }
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::StateRepends,
        &["603.8"],
        &[
            "a-state-trigger-on-counters-pends-once-and-exiles-its-source",
            "a-state-trigger-over-a-count-pends-once-and-still-resolves",
        ],
    ),
    (
        M::StateCountKeepsSource,
        &["603.8"],
        &["a-state-trigger-over-a-count-pends-once-and-still-resolves"],
    ),
    (
        M::StateAtPriorityOnly,
        &["603.8"],
        &["a-state-trigger-hears-a-state-that-lasts-only-during-a-resolution"],
    ),
    (
        M::MovesGoneSource,
        &["400.7"],
        &["a-state-trigger-whose-source-left-in-response-gains-nothing"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::StateRepends, "gx-core::trigger::check_state"),
    (M::StateAtPriorityOnly, "gx-core::act::commit"),
    (M::MovesGoneSource, "gx-core::exec::pay::pay_resolve"),
    (M::StateCountKeepsSource, "gx-compile::layout::statetrig"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
