// group: SkipStep + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::skip_step`: wrong engines for lasting
//! step-skip replacement effects on permanents (CR 614.10; #7324).

group! {
    SkipStep;
    /// A step-skip replacement ignores which beginning-phase step is beginning
    /// and drops Untap, Upkeep, and Draw alike (wrong, CR 614.10).
    SkipStepIgnoresWhichStep,
    /// A step-skip replacement affects every player regardless of its player
    /// scope (wrong, CR 614.10).
    SkipStepAffectsEverySeat,
    /// A step-skip permanent keeps functioning after leaving the battlefield
    /// (wrong, CR 113.6, 614.4).
    StepSkipOutlivesSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SkipStepIgnoresWhichStep, "skip-step-ignores-which-step"),
    (M::SkipStepAffectsEverySeat, "skip-step-affects-every-seat"),
    (M::StepSkipOutlivesSource, "skip-step-outlives-source"),
];

/// No engine point here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SkipStepIgnoresWhichStep,
        &["614.10"],
        &[
            "a-real-skip-your-draw-step-permanent-skips-only-its-controllers-draw-step",
            "a-real-players-skip-their-untap-steps-leaves-both-players-permanents-tapped",
            "a-real-players-skip-their-upkeep-steps-skips-upkeep-triggers-but-keeps-draw",
        ],
    ),
    (
        M::SkipStepAffectsEverySeat,
        &["614.10"],
        &["a-real-skip-your-draw-step-permanent-skips-only-its-controllers-draw-step"],
    ),
    (
        M::StepSkipOutlivesSource,
        &["113.6", "614.4"],
        &["a-real-skip-your-draw-step-ends-when-the-permanent-leaves"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SkipStepIgnoresWhichStep, "gx-core::replace::qual"),
    (M::SkipStepAffectsEverySeat, "gx-view::repl_index::skip_step"),
    (M::StepSkipOutlivesSource, "gx-view::repl_index::skip_step"),
];
