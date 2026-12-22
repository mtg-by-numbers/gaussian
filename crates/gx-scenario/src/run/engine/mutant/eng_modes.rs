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
    /// A modal activated ability skips its mode stage: it goes on the stack
    /// with no mode chosen (CR 602.2b, 700.2a).
    ActivateSkipsModeStage,
    /// An activated ability lists a mode none of whose targets has a legal
    /// candidate (CR 700.2a).
    ActivateModeListedWithoutTarget,
    /// The waiting triggers of a source that has left forget which modes the
    /// others chose (CR 700.2b, 603.10a).
    DepartedSourceModesForgotten,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ModalTriggerSkipsModeStage, "modal-trigger-skips-mode-stage"),
    (M::ModalRangeTakesEveryTarget, "modal-range-takes-every-target"),
    (M::ModeIgnoresOwnTargets, "mode-ignores-own-targets"),
    (M::ActivateSkipsModeStage, "activate-skips-mode-stage"),
    (M::ActivateModeListedWithoutTarget, "activate-mode-listed-without-target"),
    (M::DepartedSourceModesForgotten, "departed-source-modes-forgotten"),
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
    (
        M::ActivateSkipsModeStage,
        &["700.2a"],
        &["a-modal-ability-is-chosen-as-it-is-activated"],
    ),
    (
        M::ActivateModeListedWithoutTarget,
        &["700.2a"],
        &["an-activated-mode-with-no-target-is-not-offered"],
    ),
    (
        M::DepartedSourceModesForgotten,
        &["700.2b"],
        &[
            "a-real-modal-trigger-of-a-departed-source-remembers-the-modes-its-waiting-triggers-chose",
            "a-real-modal-trigger-of-a-departed-source-remembers-a-mode-chosen-before-it-left",
        ],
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
    (M::ActivateSkipsModeStage, "gx-core::control::activate"),
    (M::ActivateModeListedWithoutTarget, "gx-core::control::activate"),
    (M::DepartedSourceModesForgotten, "gx-core::control::trigger::targets"),
];
