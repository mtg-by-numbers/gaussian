//! `gx-scenario::run::engine::mutant::m1p_choose`: the wrong compiles of the
//! M1P-19 lane (choices on resolution, CR 608.2d). A variant is a one-line
//! wrong branch in `gx-compile::routine::m1p_choose` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`], read by `cr_compile`'s `compile_toggle`).

use super::hooks::Hooks;

group! {
    M1pChoose;
    /// "Discard any number of cards" puts the chosen cards into exile, not
    /// their owner's graveyard (wrong, CR 701.9a).
    DiscardAnyToExile,
    /// "Sacrifice any number of other permanents" lists one pick, not as many
    /// as the controller chooses (wrong, CR 608.2d).
    SacrificeAnyPicksOne,
    /// A discard whose cards a later instruction reads moves them with no
    /// discard cause, so no discard replacement or trigger sees it (wrong,
    /// CR 701.9a).
    DiscardThisWayNoCause,
    /// Returning any number of permanents via `CHOOSE_OBJS` caps the pick list
    /// at one permanent instead of letting the controller pick as many as they
    /// choose (wrong, CR 608.2d).
    ChosenMovePicksOne,
    /// Tapping any number of untapped permanents via `CHOOSE_OBJS` caps the
    /// pick list at one permanent instead of any number (wrong, CR 608.2d).
    TapAnyChoosePicksOne,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardAnyToExile,
        &["701.9a"],
        &["a-real-saga-discards-any-number-then-draws-that-many"],
    ),
    (
        M::SacrificeAnyPicksOne,
        &["701.21a"],
        &["a-real-sacrifice-of-any-number-is-one-pick-list"],
    ),
    (
        M::DiscardThisWayNoCause,
        &["701.9a"],
        &["a-spell-reads-the-cards-it-discarded-this-way"],
    ),
    (
        M::ChosenMovePicksOne,
        &["608.2d"],
        &["a-real-spell-returns-any-number-of-lands-and-pumps-by-that-many"],
    ),
    (
        M::TapAnyChoosePicksOne,
        &["608.2d"],
        &["a-real-spell-taps-any-number-of-creatures-for-life"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiscardAnyToExile, "gx-compile::routine::m1p_choose"),
    (M::SacrificeAnyPicksOne, "gx-compile::routine::sacrifice_any"),
    (M::DiscardThisWayNoCause, "gx-compile::routine::discard_this_way"),
    (M::ChosenMovePicksOne, "gx-compile::routine::chosen"),
    (M::TapAnyChoosePicksOne, "gx-compile::routine::m1z_9"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DiscardAnyToExile => "discard-any-to-exile",
        M::SacrificeAnyPicksOne => "sacrifice-any-one",
        M::DiscardThisWayNoCause => "discard-this-way-no-cause",
        M::ChosenMovePicksOne => "chosen-move-one",
        M::TapAnyChoosePicksOne => "tap-any-one",
    }
}

/// The snapshot and hook plan of one of this group's wrong compiles: a
/// program-only group runs no engine hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
