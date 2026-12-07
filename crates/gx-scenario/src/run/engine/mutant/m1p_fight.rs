//! `gx-scenario::run::engine::mutant::m1p_fight`: the wrong engines of the
//! M1P-12b lane: wrong compiles of real cards, each turned on as a
//! `gx_compile::toggle` while the oracle card table is built
//! ([`toggle`], `Mutation::compile_toggle`).

use super::hooks::Hooks;

group! {
    M1pFight;
    /// "Choose one that hasn't been chosen" compiles with no mode memory:
    /// a mode chosen before is offered again (wrong, CR 700.2b).
    UnchosenModesForgotten,
    /// "Each opponent other than that player" compiles with no skip of the
    /// named seat: the damaged player takes the damage too (wrong, CR 102.3).
    OtherOpponentsIncludeNamed,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnchosenModesForgotten,
        &["700.2b"],
        &["a-mode-chosen-before-is-not-offered-again"],
    ),
    (
        M::OtherOpponentsIncludeNamed,
        &["102.3"],
        &["each-other-opponent-takes-the-damage-and-a-mode-is-chosen-once-a-turn"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::UnchosenModesForgotten,
        "gx-compile::routine::m1p_fight",
    ),
    (M::OtherOpponentsIncludeNamed, "gx-compile::routine::seats"),
];

/// The wrong-compile toggle each turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::UnchosenModesForgotten => "unchosen-modes-forgotten",
        M::OtherOpponentsIncludeNamed => "other-opponents-include-named",
    }
}

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
