//! `gx-scenario::run::engine::mutant::eng_step_host`: the engine point for the
//! object a step trigger's "that creature" names when the row is about the
//! controller of the enchanted object (CR 303.4, 603.2). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngStepHost;
    /// A host-controller step row's event group names the Aura itself, not the
    /// object it is attached to (CR 303.4, 603.2 broken).
    StepGroupNamesSource,
    /// A compiled trigger's event-group member 0 shadows its event player seat
    /// in `ctx.event_a` (CR 303.4, 503.1, 603.10a, 608.2h broken).
    GroupOverridesEventPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::StepGroupNamesSource, "step-group-names-source"),
    (M::GroupOverridesEventPlayer, "group-overrides-event-player"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::StepGroupNamesSource,
        &["503.1", "513.1"],
        &[
            "an-aura-upkeep-trigger-puts-a-counter-on-the-creature-it-enchants",
            "a-real-aura-destroys-the-creature-that-stayed-home",
            "a-real-aura-that-moved-still-destroys-the-creature-it-was-on",
        ],
    ),
    (
        M::GroupOverridesEventPlayer,
        &["503.1", "608.2h"],
        &[
            "an-aura-dies-trigger-deals-lki-toughness-to-dying-creatures-controller",
            "an-aura-upkeep-trigger-damages-controller-and-taps-enchanted-creature",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::StepGroupNamesSource, "gx-core::trigger::subject"),
    (M::GroupOverridesEventPlayer, "gx-core::control::resolve"),
];
