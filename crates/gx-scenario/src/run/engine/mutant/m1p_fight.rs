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
    /// "You win the game" compiles to the controller leaving the game: the
    /// seat that should win loses (wrong, CR 104.2b, 104.3e).
    WinGameLosesInstead,
    /// The base size an effect sets to a number it works out is added to the
    /// size the object has, as a pump is (wrong, CR 613.4b against 613.4c).
    SetBasePtIsAPump,
    /// The base size an effect sets to a number it works out is clamped at 0
    /// as a pump's amount is: a negative one is lost (wrong, CR 107.1b).
    SetBasePtClamps,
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
        &[
            "each-other-opponent-takes-the-damage-and-a-mode-is-chosen-once-a-turn",
            "a-real-spell-cast-lets-each-opponent-of-its-caster-draw",
            "a-real-dead-creature-pays-each-opponent-of-its-controller",
        ],
    ),
    (
        M::WinGameLosesInstead,
        &["104"],
        &["a-real-upkeep-card-makes-its-controller-win-at-fifty-life"],
    ),
    (
        M::SetBasePtIsAPump,
        &["613"],
        &[
            "a-real-spell-sets-base-size-to-its-x-for-the-creatures-you-control",
            "a-real-ability-sets-base-size-to-the-cards-in-hand-as-it-resolves",
            "a-real-x-ability-sets-base-size-and-gives-every-creature-type",
            "a-real-attack-trigger-sets-the-others-base-size-to-its-own",
        ],
    ),
    (
        M::SetBasePtClamps,
        &["107.1b"],
        &["a-real-attack-trigger-sets-the-others-base-size-to-a-negative-power", "a-real-base-power-is-set-to-one-more-than-a-greatest-power-below-zero"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::UnchosenModesForgotten,
        "gx-compile::routine::m1p_fight",
    ),
    (M::OtherOpponentsIncludeNamed, "gx-compile::routine::seats"),
    (M::WinGameLosesInstead, "gx-compile::routine::m1p_fight"),
    (M::SetBasePtIsAPump, "gx-compile::effects::dynamic"),
    (M::SetBasePtClamps, "gx-compile::effects::dynamic"),
];

/// The wrong-compile toggle each turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::UnchosenModesForgotten => "unchosen-modes-forgotten",
        M::OtherOpponentsIncludeNamed => "other-opponents-include-named",
        M::WinGameLosesInstead => "win-game-loses-instead",
        M::SetBasePtIsAPump => "set-base-pt-is-a-pump",
        M::SetBasePtClamps => "set-base-pt-clamps",
    }
}

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
