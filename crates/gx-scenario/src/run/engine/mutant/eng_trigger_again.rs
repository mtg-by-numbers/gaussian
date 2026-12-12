// group: EngTriggerAgain + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_trigger_again`: the engine points for
//! an ability that triggers an additional time (CR 603.2d). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngTriggerAgain;
    /// The observe step reads no extra-trigger ability: an ability triggers
    /// once however many permanents make it trigger again (CR 603.2d).
    TriggersOnceOnly,
    /// Two extra-trigger permanents multiply their triggers instead of adding
    /// them (CR 603.2d).
    ExtraTriggersMultiply,
    /// An extra-trigger ability that names a cause doubles every event the
    /// ability hears, not only that one (CR 603.2d).
    ExtraTriggerIgnoresCause,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TriggersOnceOnly, "extra-triggers-once-only"),
    (M::ExtraTriggersMultiply, "extra-triggers-multiply"),
    (M::ExtraTriggerIgnoresCause, "extra-trigger-ignores-cause"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggersOnceOnly,
        &["603.2d"],
        &["an-extra-trigger-permanent-makes-an-enter-trigger-happen-once-more"],
    ),
    (
        M::ExtraTriggersMultiply,
        &["603.2d"],
        &["an-extra-trigger-permanent-makes-an-enter-trigger-happen-once-more"],
    ),
    (
        M::ExtraTriggerIgnoresCause,
        &["603.2d"],
        &["an-extra-trigger-named-for-creatures-ignores-other-permanents-entering"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggersOnceOnly, "gx-core::trigger::again"),
    (M::ExtraTriggersMultiply, "gx-core::trigger::again"),
    (M::ExtraTriggerIgnoresCause, "gx-core::trigger::again"),
];
