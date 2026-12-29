// group: CostCountersChosen + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::cost_counters_chosen`: wrong engines for
//! the cost that removes counters from a permanent its payer chooses (CR 118.3,
//! 602.2b); the wrong compile of "you may put the card you found onto
//! the battlefield" (CR 608.2d) is the rule-wide `MayForced`. Each engine
//! point is a cold `gx_state::mutant::on` point in `gx-core`'s activation cost
//! stage. Debug builds only.

group! {
    CostCountersChosen;
    /// The cost takes no counter from the permanent chosen (wrong, CR 118.3).
    RemoveFromTakesNone,
    /// A permanent holding no counter is offered to pay the cost (wrong, CR
    /// 602.2b).
    RemoveFromNeedsNone,
    /// A cost of counters of any kind from the source takes none (wrong, CR
    /// 118.3).
    AnyKindTakesNone,
    /// A source with no counter is offered a cost of counters of any kind (wrong,
    /// CR 602.2b).
    AnyKindNeedsNone,
    /// A cost of counters of any kind takes from one kind only, however many
    /// it owes (wrong, CR 118.3).
    AnyKindFirstOnly,
    /// Of counters of several kinds those with the lowest id go, and nobody is asked (wrong, CR 601.2h).
    KindsNotAsked,
    /// A kind of which the last counter was said may be said again (wrong, CR 118.3).
    KindSaidTooOften,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RemoveFromTakesNone, "remove-counters-from-takes-none"),
    (M::RemoveFromNeedsNone, "remove-counters-from-needs-none"),
    (M::AnyKindTakesNone, "remove-counters-any-takes-none"),
    (M::AnyKindNeedsNone, "remove-counters-any-needs-none"),
    (M::AnyKindFirstOnly, "remove-counters-any-first-kind-only"),
    (M::KindsNotAsked, "cost-counter-kinds-not-asked"),
    (M::KindSaidTooOften, "cost-counter-kind-said-too-often"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RemoveFromTakesNone,
        &["118.3"],
        &["a-real-counter-removal-cost-takes-a-counter-from-a-permanent-you-choose"],
    ),
    (
        M::RemoveFromNeedsNone,
        &["118.3"],
        &["a-real-counter-removal-cost-takes-a-counter-from-a-permanent-you-choose"],
    ),
    (
        M::AnyKindTakesNone,
        &["118.3"],
        &["a-real-remove-a-counter-cost-takes-counters-of-any-kind"],
    ),
    (
        M::AnyKindNeedsNone,
        &["118.3"],
        &["a-real-remove-a-counter-cost-takes-counters-of-any-kind"],
    ),
    (
        M::AnyKindFirstOnly,
        &["118.3"],
        &["a-real-remove-a-counter-cost-takes-counters-of-any-kind"],
    ),
    (
        M::KindsNotAsked,
        &["118.3"],
        &[
            "a-real-cost-of-two-counters-asks-which-kinds-go",
            "a-real-cost-of-two-counters-takes-two-of-one-kind",
            "a-real-cost-of-one-counter-asks-which-kind-goes",
            "a-real-counter-off-another-permanent-is-of-the-kind-its-player-says",
        ],
    ),
    (
        M::KindSaidTooOften,
        &["118.3"],
        &["a-real-cost-of-two-counters-asks-which-kinds-go"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RemoveFromTakesNone, "gx-core::control::activate::costs"),
    (M::RemoveFromNeedsNone, "gx-core::control::activate::costs"),
    (M::AnyKindTakesNone, "gx-core::control::activate::costs"),
    (M::AnyKindNeedsNone, "gx-core::control::activate::costs"),
    (M::AnyKindFirstOnly, "gx-core::control::activate::costs"),
    (M::KindsNotAsked, "gx-core::control::activate::costs"),
    (M::KindSaidTooOften, "gx-core::control::activate::costs"),
];
