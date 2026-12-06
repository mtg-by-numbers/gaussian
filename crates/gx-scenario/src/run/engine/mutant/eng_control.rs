//! `gx-scenario::run::engine::mutant::eng_control`: engine points for the
//! control follow (CR 800.4c) and for suspend (CR 116.2f, 702.62a, 702.62b,
//! 702.62d). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngControl;
    /// A control effect that ends after the default controller left hands the
    /// object back to the departed seat instead of exiling it (CR 800.4c).
    ControlRevertsToDeparted,
    /// Suspend's special action exiles the card with no time counter (CR
    /// 702.62a).
    SuspendNoCounters,
    /// Suspend's special action is listed whatever the card's timing (CR
    /// 702.62a: only when its owner could begin to cast it).
    SuspendAnyTime,
    /// Suspend's upkeep trigger never triggers (CR 702.62a).
    SuspendUpkeepIgnored,
    /// The upkeep trigger triggers for a card with suspend and no time
    /// counter, which is not suspended (CR 702.62b).
    SuspendTicksWithoutCounters,
    /// Removing the last time counter triggers nothing (CR 702.62a).
    SuspendLastCounterIgnored,
    /// A creature spell cast by its suspend trigger gets no haste (CR
    /// 702.62a).
    SuspendHasteIgnored,
    /// The suspend trigger's cast pays the card's mana cost (CR 702.62a,
    /// 702.62d: "without paying its mana cost").
    SuspendCastPaysManaCost,
    /// Suspend's haste survives the permanent changing controller (CR 702.62a).
    SuspendHasteKept,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ControlRevertsToDeparted,
        "control-reverts-to-departed-seat",
    ),
    (M::SuspendNoCounters, "suspend-no-counters"),
    (M::SuspendAnyTime, "suspend-any-time"),
    (M::SuspendUpkeepIgnored, "suspend-upkeep-ignored"),
    (
        M::SuspendTicksWithoutCounters,
        "suspend-ticks-without-counters",
    ),
    (M::SuspendLastCounterIgnored, "suspend-last-counter-ignored"),
    (M::SuspendHasteIgnored, "suspend-haste-ignored"),
    (M::SuspendCastPaysManaCost, "suspend-cast-pays-mana-cost"),
    (M::SuspendHasteKept, "suspend-haste-kept"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// The scenario that casts a suspended creature (CR 702.62a).
const CAST: &str = "a-real-suspended-creature-is-cast-with-haste";

/// The scenario whose suspended card is not cast (CR 702.62a, 702.62b).
const DECLINED: &str = "a-real-suspended-card-not-cast-stays-in-exile";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ControlRevertsToDeparted,
        &["800.4c"],
        &["a-control-effect-ending-after-its-default-controller-left-exiles-it"],
    ),
    (
        M::SuspendNoCounters,
        &["702.62", "702.62a", "702.62b", "116.2f"],
        &["a-real-suspend-card-is-exiled-with-its-time-counters"],
    ),
    (
        M::SuspendAnyTime,
        &["702.62a", "116.2f"],
        &["a-real-suspend-card-waits-for-its-owners-main-phase"],
    ),
    (
        M::SuspendUpkeepIgnored,
        &["702.62", "702.62a"],
        &[CAST, DECLINED],
    ),
    (M::SuspendTicksWithoutCounters, &["702.62b"], &[DECLINED]),
    (M::SuspendLastCounterIgnored, &["702.62a"], &[CAST, DECLINED]),
    (M::SuspendHasteIgnored, &["702.62a"], &[CAST]),
    (M::SuspendCastPaysManaCost, &["702.62d"], &[CAST]),
    (
        M::SuspendHasteKept,
        &["702.62a"],
        &["a-suspended-creature-loses-haste-when-another-player-takes-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ControlRevertsToDeparted,
        "gx-core::control::follow::sync_at",
    ),
    (M::SuspendNoCounters, "gx-core::control::special::suspend"),
    (M::SuspendAnyTime, "gx-core::control::cast::suspend"),
    (M::SuspendUpkeepIgnored, "gx-core::trigger::suspend"),
    (M::SuspendTicksWithoutCounters, "gx-core::trigger::suspend"),
    (M::SuspendLastCounterIgnored, "gx-core::trigger::suspend"),
    (M::SuspendHasteIgnored, "gx-view::ce::riot"),
    (M::SuspendCastPaysManaCost, "gx-core::trigger::suspend"),
    (M::SuspendHasteKept, "gx-core::control::cast::suspend"),
];
