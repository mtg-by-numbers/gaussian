// group: EngDilemma + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_dilemma`: the engine points for
//! facing a dilemma (CR 700.17) and a permanent that was activated this turn
//! (CR 700.10). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngDilemma;
    /// Choosing modes is not facing a dilemma: nothing is counted or heard
    /// (CR 700.17).
    DilemmaUncounted,
    /// The controller faces the dilemma of modes another player chose (CR
    /// 700.17, 700.2e).
    DilemmaForController,
    /// An activated ability leaves its permanent unmarked (CR 700.10).
    ActivationBitUnset,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DilemmaUncounted, "dilemma-uncounted"),
    (M::DilemmaForController, "dilemma-for-controller"),
    (M::ActivationBitUnset, "activation-bit-unset"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DilemmaUncounted,
        &["700.17"],
        &["choosing-modes-is-facing-a-dilemma-for-the-chooser"],
    ),
    (
        M::DilemmaForController,
        &["700.17"],
        &["choosing-modes-is-facing-a-dilemma-for-the-chooser"],
    ),
    (
        M::ActivationBitUnset,
        &["700.10"],
        &["a-permanent-that-was-activated-this-turn-is-marked-for-the-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DilemmaUncounted, "gx-core::trigger::dilemma"),
    (M::DilemmaForController, "gx-core::control::cast::modes::chooser"),
    (M::ActivationBitUnset, "gx-core::control::activate::stages"),
];
