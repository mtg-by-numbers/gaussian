//! `gx-scenario::run::engine::mutant::m1p_delayed`: the wrong compiles of the
//! M1P-17 delayed-return lane (CR 603.7, 603.7c). A variant is a wrong branch
//! in `gx-compile::routine` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`], read by `cr_compile`'s
//! `compile_toggle`).

use super::hooks::Hooks;

group! {
    M1pDelayed;
    /// Exiling several objects and returning them at the beginning of the next
    /// end step makes one delayed trigger per object instead of one for the
    /// whole exiled set, posing a trigger-order choice among them (wrong,
    /// CR 603.7c).
    DelayedReturnPerObject,
    /// An exile that returns its objects at the next end step makes the delayed
    /// trigger only when one of them reached exile, so an ability whose object
    /// is already gone, or a spell with no targets, makes none (wrong, CR 603.7a).
    DelayedReturnNeedsExile,
    /// "Either of those creatures" of a delayed trigger is the source of the ability (wrong, CR 603.7c).
    FollowedGroupIsSource,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DelayedReturnPerObject,
        &["603.7c"],
        &["a-real-x-exile-makes-one-delayed-return-trigger-for-the-whole-set"],
    ),
    (
        M::DelayedReturnNeedsExile,
        &["603.7c", "115.6"],
        &[
            "an-exile-and-return-ability-used-twice-in-response-makes-two-delayed-returns",
            "a-real-exile-of-no-targets-still-makes-its-delayed-return",
        ],
    ),
    (
        M::FollowedGroupIsSource,
        &["603.7c"],
        &[
            "a-real-enchantment-counts-each-of-the-two-attackers-that-hit-a-player-that-combat",
            "a-real-enchantment-gives-a-counter-to-both-of-its-two-attackers",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DelayedReturnPerObject, "gx-compile::routine::word"),
    (M::DelayedReturnNeedsExile, "gx-compile::routine::until"),
    (
        M::FollowedGroupIsSource,
        "gx-compile::routine::delayed_trigger",
    ),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DelayedReturnPerObject => "delayed-return-per-object",
        M::DelayedReturnNeedsExile => "delayed-return-needs-exile",
        M::FollowedGroupIsSource => "followed-group-is-the-source",
    }
}

/// The snapshot and hook plan of one of this group's wrong compiles: a
/// program-only group runs no engine hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
