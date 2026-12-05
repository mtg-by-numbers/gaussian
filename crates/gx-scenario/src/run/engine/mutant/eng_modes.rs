//! `gx-scenario::run::engine::mutant::eng_modes`: engine points for modal
//! spells and triggers (CR 700.2b, 700.2c, 700.2f). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngModes;
    /// A modal triggered ability skips its mode stage: it is put on the stack
    /// with no mode chosen (CR 700.2b).
    ModalTriggerSkipsModeStage,
    /// A modal spell on the stack owns every target of the card, not just the
    /// chosen modes' (CR 700.2c).
    ModalRangeTakesEveryTarget,
    /// A mode is listed although none of its own targets has a legal
    /// candidate (CR 700.2f).
    ModeIgnoresOwnTargets,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ModalTriggerSkipsModeStage, "modal-trigger-skips-mode-stage"),
    (M::ModalRangeTakesEveryTarget, "modal-range-takes-every-target"),
    (M::ModeIgnoresOwnTargets, "mode-ignores-own-targets"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ModalTriggerSkipsModeStage,
        &["700.2b"],
        &["a-triggered-mode-is-chosen-as-the-trigger-goes-on-the-stack"],
    ),
    (
        M::ModalRangeTakesEveryTarget,
        &["700.2c"],
        &["a-mode-asks-targets-only-for-itself"],
    ),
    (
        M::ModeIgnoresOwnTargets,
        &["700.2f"],
        &["a-mode-asks-targets-only-for-itself"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ModalTriggerSkipsModeStage,
        "gx-core::control::trigger::put_rows",
    ),
    (
        M::ModalRangeTakesEveryTarget,
        "gx-core::control::cast::modes::modal_range",
    ),
    (
        M::ModeIgnoresOwnTargets,
        "gx-core::control::cast::modes::feasible_mode",
    ),
];
