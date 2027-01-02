//! `gx-scenario::run::engine::mutant::lo8_trig`: engine points for triggered
//! abilities (CR 603.1 to 603.10). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a
//! `HOMES` row and the `on(..)` call site.

group! {
    Lo8Trig;
    /// `TAP` stages a tap event for a permanent that is already tapped, so a
    /// "becomes tapped" trigger fires without a change (wrong, CR 603.2e).
    TapIgnoresTappedState,
    /// A face-down permanent keeps its printed triggered abilities in the trigger
    /// index, so a hidden object triggers (wrong, CR 603.2f).
    FaceDownSourceTriggers,
    /// A modal trigger's mode decision lists every mode, including one whose
    /// target has no legal candidate (wrong, CR 603.3c, 700.2a).
    TriggerModeListedWithoutTarget,
    /// A trigger on any of several events lowers only its first alternative, so
    /// the other conditions never trigger the shared effect (wrong, CR 603.1b).
    AnyOfFirstAlternativeOnly,
    /// A trigger on any of several events lowers each alternative past the
    /// ability hooks, so "up to one target" refuses there (wrong, CR 601.2c,
    /// 603.1b).
    OrTriggerDropsUpTo,
    /// A trigger on any of several events, given to an object, gives only its
    /// first event, so the object never triggers on the others (wrong, CR
    /// 603.1b, 613.1f).
    GivenOrTriggerFirstEventOnly,
    /// A trigger on any of several events under a condition on the event keeps
    /// the condition on the first event only, so the others trigger whenever
    /// they occur (wrong, CR 603.2, 603.4).
    OrTriggerDropsTheCondition,
    /// "From anywhere other than" a zone asks where the object is now, not what it left (CR 603.6c broken).
    ElsewhereReadsWhereItIs,
    /// The events of one trigger on any of several, with "only once each
    /// turn", each count the limit apart, so the one ability triggers once for
    /// each event in a turn (wrong, CR 603.2h).
    SharedLimitCountsEachEvent,
    /// A trigger that holds an event group (its effect reads the object that
    /// triggered it) does not spend its "only once each turn", so it triggers on
    /// every event of the turn (wrong, CR 603.2h).
    GroupedTriggerSpendsNoLimit,
    /// A static or effect that gives its object "this creature can't be
    /// blocked" (a rule about the grantee alone) lowers to no change, so the
    /// grant gives nothing (wrong, CR 613.1f, 113.10, 509.1b).
    GrantedSelfRuleDropped,
    /// A rule a creature was granted ("can't be blocked") outlives a later
    /// "loses all abilities" (wrong, CR 613.1f, 613.7, 113.10).
    GrantedRuleSurvivesLoss,
    /// A permanent put onto the battlefield with an effect that takes all its
    /// abilities keeps the enters triggers its printed abilities pended (wrong,
    /// CR 603.6a, 613.1f, 614.12).
    ArrivalNoAbilitiesKeepsEnterTriggers,
    /// A permanent put onto the battlefield with an effect that takes all its
    /// abilities still applies its own entry modifiers such as entering tapped
    /// or with counters (wrong, CR 614.12, 613.1f, 611.2e).
    ArrivalNoAbilitiesKeepsEnterModifiers,
    /// Two effects that each give an object one "only once each turn" ability
    /// give it one use, not one for each instance (wrong, CR 113.2c).
    LikeInstancesShareALimit,
    /// An effect that gives an object every other printed ability of its source
    /// gives it none of them, but vigilance (wrong, CR 113.10).
    GivenOtherAbilitiesDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::TapIgnoresTappedState, "tap-ignores-tapped-state"),
    (M::ElsewhereReadsWhereItIs, "elsewhere-reads-where-it-is"),
    (M::FaceDownSourceTriggers, "face-down-source-triggers"),
    (M::GrantedRuleSurvivesLoss, "granted-rule-survives-loss"),
    (
        M::ArrivalNoAbilitiesKeepsEnterTriggers,
        "arrival-no-abilities-keeps-enter-triggers",
    ),
    (
        M::ArrivalNoAbilitiesKeepsEnterModifiers,
        "arrival-no-abilities-keeps-enter-modifiers",
    ),
    (M::SharedLimitCountsEachEvent, "shared-limit-counts-each-event"),
    (
        M::GroupedTriggerSpendsNoLimit,
        "grouped-trigger-spends-no-limit",
    ),
    (
        M::TriggerModeListedWithoutTarget,
        "trigger-mode-listed-without-target",
    ),
    (M::LikeInstancesShareALimit, "like-instances-share-a-limit"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TapIgnoresTappedState,
        &["603.2e"],
        &["a-becomes-tapped-trigger-fires-only-on-a-real-change"],
    ),
    (
        M::FaceDownSourceTriggers,
        &["603.2f"],
        &["a-face-down-permanent-has-no-triggers"],
    ),
    (
        M::TriggerModeListedWithoutTarget,
        &["603.3c"],
        &["a-modal-trigger-lists-only-modes-with-a-target"],
    ),
    (
        M::AnyOfFirstAlternativeOnly,
        &["603.1b"],
        &[
            "a-trigger-on-either-of-two-events-shares-one-body",
            "a-real-creature-spell-that-becomes-a-target-draws-its-controller-a-card",
            "a-real-card-in-a-graveyard-returns-after-a-red-spell-or-a-red-planeswalker-hit",
            "a-real-red-creature-or-spell-that-deals-damage-hits-its-controller-as-hard",
        ],
    ),
    (
        M::OrTriggerDropsUpTo,
        &["603.1b"],
        &["a-trigger-on-either-of-two-events-keeps-its-up-to-target"],
    ),
    (
        M::GivenOrTriggerFirstEventOnly,
        &["603.1b"],
        &[
            "a-given-trigger-on-either-of-two-events-triggers-on-each",
            "a-trigger-given-by-a-spell-on-either-of-two-events-triggers-on-each",
        ],
    ),
    (
        M::OrTriggerDropsTheCondition,
        &["603.4"],
        &["a-trigger-on-either-of-two-events-under-a-condition-keeps-it-on-both"],
    ),
    (
        M::ElsewhereReadsWhereItIs,
        &["603.6c"],
        &[
            "a-real-creature-hears-a-creature-card-that-dies-is-milled-or-leaves-a-graveyard-once",
            "a-real-creature-grows-as-an-artifact-of-its-owner-reaches-a-graveyard",
        ],
    ),
    (
        M::SharedLimitCountsEachEvent,
        &["603.2h"],
        &["a-trigger-on-either-of-two-events-once-each-turn-triggers-once-for-both"],
    ),
    (
        M::GroupedTriggerSpendsNoLimit,
        &["603.2h"],
        &[
            "a-cast-trigger-limited-to-once-each-turn-triggers-once-for-each-ability",
            "a-trigger-on-a-group-of-tokens-limited-to-once-each-turn-triggers-once",
        ],
    ),
    (
        M::GrantedSelfRuleDropped,
        &["509.1b"],
        &["a-real-ogre-that-is-not-paid-off-cannot-be-blocked"],
    ),
    (
        M::GrantedRuleSurvivesLoss,
        &["509.1b"],
        &["a-granted-unblockable-rule-ends-with-a-later-loss-of-all-abilities"],
    ),
    (
        M::ArrivalNoAbilitiesKeepsEnterTriggers,
        &["611.3c"],
        &["a-creature-returned-with-no-abilities-does-not-trigger-its-enters-ability"],
    ),
    (
        M::ArrivalNoAbilitiesKeepsEnterModifiers,
        &["614.12"],
        &["a-creature-returned-with-no-abilities-enters-untapped"],
    ),
    (
        M::LikeInstancesShareALimit,
        &["113.2c"],
        &[
            "two-effects-that-give-one-ability-with-a-limit-each-give-it-a-use",
            "an-ability-with-a-limit-given-again-later-that-turn-has-a-use-of-its-own",
        ],
    ),
    (
        M::GivenOtherAbilitiesDropped,
        &["113.7"],
        &["a-given-other-abilities-of-an-exiled-card-are-a-lasting-grant"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TapIgnoresTappedState, "gx-core::exec::obj_ops"),
    (M::FaceDownSourceTriggers, "gx-view::trig_index::rebuild"),
    (
        M::TriggerModeListedWithoutTarget,
        "gx-core::control::trigger::modes",
    ),
    (M::AnyOfFirstAlternativeOnly, "gx-front::lower::anyof"),
    (M::OrTriggerDropsUpTo, "gx-front::lower::anyof"),
    (M::GivenOrTriggerFirstEventOnly, "gx-front::lower::grant"),
    (M::OrTriggerDropsTheCondition, "gx-front::lower::anyof"),
    (M::ElsewhereReadsWhereItIs, "gx-core::trigger::program"),
    (M::SharedLimitCountsEachEvent, "gx-core::trigger::group"),
    (M::GrantedSelfRuleDropped, "gx-front::lower::grant"),
    (M::GrantedRuleSurvivesLoss, "gx-view::chars"),
    (M::LikeInstancesShareALimit, "gx-view::trig_index::rebuild"),
    (
        M::ArrivalNoAbilitiesKeepsEnterTriggers,
        "gx-core::exec::effect",
    ),
    (
        M::ArrivalNoAbilitiesKeepsEnterModifiers,
        "gx-core::exec::effect",
    ),
    (M::GivenOtherAbilitiesDropped, "gx-front::lower::statics"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AnyOfFirstAlternativeOnly => Some("anyof-first-alternative-only"),
        M::OrTriggerDropsUpTo => Some("or-trigger-drops-up-to"),
        M::GivenOrTriggerFirstEventOnly => Some("given-or-trigger-first-event-only"),
        M::OrTriggerDropsTheCondition => Some("or-trigger-drops-the-condition"),
        M::GrantedSelfRuleDropped => Some("granted-self-rule-dropped"),
        M::GivenOtherAbilitiesDropped => Some("given-other-abilities-dropped"),
        _ => None,
    }
}
