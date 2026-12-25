// group: SkipChoice + HOMES + POINTS + SCOPED
//! `gx-scenario::run::engine::mutant::skip_choice`: wrong engine for ordering
//! a one-time step skip beside a lasting or this-turn step-skip replacement
//! (CR 616.1, 614.10; #7515).

group! {
    SkipChoice;
    /// A one-time step skip in `TurnPlan.skips` is consumed before `StepBegin`
    /// replacement effects are probed, so the affected player is never asked
    /// which skip applies (wrong, CR 616.1, 614.10).
    OneTimeSkipBeforeReplace,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::OneTimeSkipBeforeReplace, "one-time-skip-before-replace")];

/// No engine point here is rule-wide: claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OneTimeSkipBeforeReplace,
    &["616.1"],
    &[
        "a-real-lasting-and-one-time-draw-skip-ask-which-applies",
        "a-real-lasting-and-one-time-draw-skip-choosing-one-time-spends-it",
        "a-real-lasting-and-one-time-untap-skip-ask-which-applies",
        "a-real-lasting-and-one-time-upkeep-skip-ask-which-applies",
        "a-real-this-turn-and-next-draw-skip-ask-which-applies",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::OneTimeSkipBeforeReplace, "gx-core::control::turn_end")];
