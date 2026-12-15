//! `gx-scenario::run::engine::mutant::r5_effects`: engine points for
//! continuous and one-shot effects (CR 610.3d). A variant is a one-line wrong
//! branch in the engine behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    R5Effects;
    /// The "until" returns of one event run one per trigger step instead of
    /// into one held batch, so the returning objects do not see each other
    /// enter (CR 610.3d, 603.6a).
    UntilReturnsOneAtATime,
    /// A return at the beginning of a step runs as a one-shot effect in the
    /// trigger step, so its controller is never asked to order it among its
    /// other triggers (CR 603.3b, 603.7).
    StepReturnIsOneShot,
    /// A departure ends the "until" records of the seat that leaves, as it
    /// does its triggers, so the card its source's leaving would return
    /// stays in exile (CR 610.3, 610.3c, 800.4a).
    LeaverUntilRecordEnds,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UntilReturnsOneAtATime, "until-returns-one-at-a-time"),
    (M::StepReturnIsOneShot, "step-return-is-one-shot"),
    (M::LeaverUntilRecordEnds, "leaver-until-record-ends"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UntilReturnsOneAtATime,
        &["610.3d"],
        &["two-until-returns-from-one-event-enter-together"],
    ),
    (
        M::StepReturnIsOneShot,
        &["603.3b"],
        &[
            "two-end-step-returns-of-one-seat-are-ordered-by-it",
            "a-return-and-an-unearth-exile-at-one-end-step-are-ordered",
            "a-return-and-an-each-end-step-trigger-are-ordered",
        ],
    ),
    (
        M::LeaverUntilRecordEnds,
        &["610.3c"],
        &["a-leavers-until-exile-returns-the-card"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntilReturnsOneAtATime, "gx-core::control::trigger::until"),
    (M::StepReturnIsOneShot, "gx-core::trigger::link"),
    (M::LeaverUntilRecordEnds, "gx-core::control::leave"),
];
