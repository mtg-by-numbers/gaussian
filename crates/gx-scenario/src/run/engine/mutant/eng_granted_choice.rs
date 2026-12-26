// group: EngGrantedChoice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_granted_choice`: engine points for an
//! "as it enters" choice a permanent grants (riot, unleash, read ahead; CR 113.10,
//! 614.1c, 614.12). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngGrantedChoice;
    /// A granted choice reaches the objects of every seat, not only those the
    /// granter's controller puts onto the battlefield (wrong, CR 614.1c, 113.10).
    GrantedChoiceAnySeat,
    /// The mark a granted unleash leaves bars its object from blocking while it
    /// has a +1/+1 counter, though the granter's static no longer applies
    /// (wrong, CR 702.98a, 611.3a, 613.1f).
    UnleashMarkBars,
    /// A grant of unleash the object has already asks nothing: one choice where
    /// each instance makes its own (wrong, CR 702.98a, 702.136b).
    ChoiceAskedOnce,
    /// A grant that adds as many counters as its granter has of the kind counts
    /// the granter's counters of every kind (wrong, CR 122.1, 614.1c).
    GranterCountersAnyKind,
    /// A grant that adds a counter for each creature that died under its
    /// controller's control this turn counts every seat's (wrong, CR 700.4, 614.1c).
    EntryTallyEverySeat,
    /// A grant that applies as long as an opponent lost life this turn reads the
    /// controller's own loss as an opponent's (wrong, CR 102.2, 119.3, 614.1c).
    EntryTallyReadsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GrantedChoiceAnySeat, "granted-choice-any-seat"),
    (M::UnleashMarkBars, "granted-unleash-mark-bars"),
    (M::ChoiceAskedOnce, "granted-choice-asked-once"),
    (M::GranterCountersAnyKind, "granter-counters-any-kind"),
    (M::EntryTallyEverySeat, "entry-tally-every-seat"),
    (M::EntryTallyReadsController, "entry-tally-reads-controller"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GrantedChoiceAnySeat,
        &["702.155a", "702.98a", "614.1c"],
        &[
            "a-real-read-ahead-granter-gives-it-only-to-its-controllers-sagas",
            "a-real-granter-gives-unleash-only-to-its-controllers-dogs",
            "another-seats-dog-is-not-asked-and-not-barred-by-the-granter",
        ],
    ),
    (
        M::ChoiceAskedOnce,
        &["702.98a", "614.1c"],
        &["a-hound-with-its-own-unleash-and-a-granted-one-chooses-twice"],
    ),
    (
        M::UnleashMarkBars,
        &["702.98a", "611.3a"],
        &["a-dog-blocks-again-when-the-granter-has-left"],
    ),
    (
        M::GranterCountersAnyKind,
        &["614.1c", "614.12"],
        &["a-real-granter-adds-as-many-counters-as-it-has-to-the-creatures-entering-after-it"],
    ),
    (
        M::EntryTallyEverySeat,
        &["614.1c", "614.12"],
        &["a-real-granter-adds-a-counter-for-each-creature-that-died-under-your-control-this-turn"],
    ),
    (
        M::EntryTallyReadsController,
        &["614.1c", "614.12"],
        &["a-real-granter-gives-a-counter-only-while-an-opponent-lost-life-this-turn"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GrantedChoiceAnySeat, "gx-core::act::entering::grant"),
    (M::UnleashMarkBars, "gx-core::control::combat::rule"),
    (M::ChoiceAskedOnce, "gx-core::act::entering::own"),
    (M::GranterCountersAnyKind, "gx-core::act::entering::grant"),
    (M::EntryTallyEverySeat, "gx-core::act::entering::grant"),
    (M::EntryTallyReadsController, "gx-core::act::entering::grant"),
];
