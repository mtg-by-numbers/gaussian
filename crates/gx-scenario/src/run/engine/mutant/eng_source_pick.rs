//! `gx-scenario::run::engine::mutant::eng_source_pick`: the engine point for
//! the choice of a source of damage (CR 120.7, 609.7a). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngSourcePick;
    /// The pick offers only permanents: a spell on the stack and an object of
    /// the command zone are no choice of a source (CR 120.7, 609.7a).
    SourcePickBattlefieldOnly,
    /// The pick leaves out an object an object on the stack refers to (a
    /// departed source, a target) or a waiting shield or delayed trigger names
    /// (CR 609.7a).
    SourcePickIgnoresStackRefs,
    /// The pick offers a card exiled "until" something leaves, which no waiting
    /// ability refers to (CR 609.7a, 610.3).
    UntilReturnIsASource,
    /// The pick offers none of several cards that one waiting delayed trigger names
    /// (CR 609.7a, 603.7).
    HeldSetIsNoSource,
    /// The pick offers a phased-out permanent that a waiting trigger or a spell on the
    /// stack refers to (CR 609.7a, 702.26b).
    PhasedOutIsASource,
    /// The pick offers none of the objects a triggered ability on the stack took with it
    /// (CR 609.7a, 603.7).
    StackGroupIsNoSource,
    /// The pick does not offer the source that a replacement made by an effect waits for (CR 609.7a).
    MadeReplacementIsForgotten,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SourcePickBattlefieldOnly, "source-pick-battlefield-only"),
    (M::SourcePickIgnoresStackRefs, "source-pick-ignores-stack-refs"),
    (M::UntilReturnIsASource, "source-pick-offers-an-until-return"),
    (M::HeldSetIsNoSource, "source-pick-ignores-a-held-set"),
    (M::PhasedOutIsASource, "source-pick-offers-a-phased-out-object"),
    (M::StackGroupIsNoSource, "source-pick-ignores-a-stack-group"),
    (M::MadeReplacementIsForgotten, "source-pick-forgets-a-made-replacement"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourcePickBattlefieldOnly,
        &["609.7a", "120.7"],
        &[
            "a-source-of-damage-may-be-a-spell-on-the-stack",
            "a-source-of-damage-may-be-an-object-of-the-command-zone",
        ],
    ),
    (
        M::SourcePickIgnoresStackRefs,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-a-sacrificed-object-its-ability-on-the-stack-refers-to",
            "a-source-pick-offers-a-card-a-stack-ability-targets",
            "a-source-pick-offers-an-object-a-waiting-shield-names",
            "a-real-source-pick-offers-a-card-that-returns-at-the-next-end-step",
            "a-real-source-pick-offers-each-of-two-cards-one-trigger-returns",
            "a-real-source-pick-offers-the-card-of-a-return-trigger-on-the-stack",
            "a-real-source-pick-offers-both-cards-of-a-return-trigger-on-the-stack",
        ],
    ),
    (
        M::UntilReturnIsASource,
        &["609.7a"],
        &["a-real-source-pick-does-not-offer-a-card-exiled-until-a-creature-leaves"],
    ),
    (
        M::HeldSetIsNoSource,
        &["609.7a"],
        &["a-real-source-pick-offers-each-of-two-cards-one-trigger-returns"],
    ),
    (
        M::PhasedOutIsASource,
        &["702.26b"],
        &[
            "a-real-source-pick-does-not-offer-a-phased-out-permanent-a-waiting-trigger-refers-to",
            "a-real-source-pick-does-not-offer-a-phased-out-target-of-a-spell",
        ],
    ),
    (
        M::StackGroupIsNoSource,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-the-card-of-a-return-trigger-on-the-stack",
            "a-real-source-pick-offers-both-cards-of-a-return-trigger-on-the-stack",
        ],
    ),
    (
        M::MadeReplacementIsForgotten,
        &["609.7a"],
        &["a-real-chosen-source-that-died-is-still-offered-while-a-made-replacement-names-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SourcePickBattlefieldOnly, "gx-core::control::choose::mixed"),
    (M::SourcePickIgnoresStackRefs, "gx-core::control::choose::mixed"),
    (M::UntilReturnIsASource, "gx-core::control::choose::mixed"),
    (M::HeldSetIsNoSource, "gx-core::control::choose::mixed"),
    (M::PhasedOutIsASource, "gx-core::control::choose::mixed"),
    (M::StackGroupIsNoSource, "gx-core::control::choose::mixed"),
    (M::MadeReplacementIsForgotten, "gx-core::control::choose::mixed"),
];
