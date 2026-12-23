//! `gx-scenario::run::engine::mutant::eng_700`: engine points for the CR 700
//! event words (700.1). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    Eng700;
    /// A batch trigger is matched once per event instead of once per event
    /// batch: three creatures entering together pend three triggers (CR 700.1,
    /// 603.2c).
    BatchTriggerPerEvent,
    /// A lifelink source's damage to two creatures at once gains life once per
    /// creature, not once: a "whenever you gain life" trigger fires twice
    /// (CR 702.15e, 119.9, 603.2c).
    LifelinkPerRecipient,
    /// A creature that leaves the battlefield is not told apart from any
    /// other permanent: "a creature you controlled left the battlefield this
    /// turn" never holds (CR 400.7).
    CreatureLeftUntallied,
    /// An "attack with" or "attack" batch trigger's group holds only its first
    /// attacker, not every declared attacker passing the filter (CR 508.3a,
    /// 603.2c).
    AttackGroupLeaderOnly,
    /// A "becomes blocked" trigger's group names no attacker, so "it" or "that
    /// creature" in its routine is nothing (CR 509.3c, 603.2).
    BlockedGroupUnnamed,
    /// A creature that dies is not tallied for the seat that controlled it:
    /// "a creature died under your control this turn" never holds (CR 700.4).
    CreatureDiedControlledUntallied,
    /// A creature that enters is not tallied for the seat that controls it:
    /// "a creature entered under your control this turn" never holds
    /// (CR 603.6a).
    CreatureEnteredUntallied,
    /// Combat damage dealt to a player by an Assassin or a commander is not
    /// tallied, so Freerunning's alternative cost is never offered
    /// (CR 702.173a).
    FreerunningDamageUntallied,
    /// Freerunning's combat-damage tally ignores a non-Assassin commander
    /// dealing combat damage to a player (CR 702.173a, 903.3).
    FreerunningIgnoresCommander,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BatchTriggerPerEvent, "batch-trigger-per-event"),
    (M::LifelinkPerRecipient, "lifelink-per-recipient"),
    (M::CreatureLeftUntallied, "creature-left-untallied"),
    (M::AttackGroupLeaderOnly, "attack-group-leader-only"),
    (M::BlockedGroupUnnamed, "blocked-group-unnamed"),
    (
        M::CreatureDiedControlledUntallied,
        "creature-died-controlled-untallied",
    ),
    (M::CreatureEnteredUntallied, "creature-entered-untallied"),
    (M::FreerunningDamageUntallied, "freerunning-damage-untallied"),
    (M::FreerunningIgnoresCommander, "freerunning-ignores-commander"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BatchTriggerPerEvent,
        &["700.1"],
        &["several-events-at-once-are-one-event-batch"],
    ),
    (
        M::LifelinkPerRecipient,
        &["702.15e"],
        &["a-lifelink-source-dealing-damage-to-two-creatures-gains-once"],
    ),
    (M::CreatureLeftUntallied, &["701.8a"], &["a-real-lesson-counts-only-a-creature-you-controlled-leaving"]),
    (
        M::AttackGroupLeaderOnly,
        &["508.1k", "608.2h"],
        &[
            "each-attacker-takes-damage-equal-to-the-number-attacking",
            "one-treasure-for-each-attacking-dinosaur-and-none-for-others",
            "a-real-count-of-the-tokens-that-entered-reads-each-of-them",
            "a-real-count-of-the-tokens-that-entered-keeps-those-that-are-gone",
        ],
    ),
    (
        M::BlockedGroupUnnamed,
        &["509.3c"],
        &["a-creature-that-becomes-blocked-gets-plus-one-plus-one"],
    ),
    (
        M::CreatureDiedControlledUntallied,
        &["603.4"],
        &["an-end-step-trigger-reads-only-a-creature-that-died-under-your-control"],
    ),
    (
        M::CreatureEnteredUntallied,
        &["603.4"],
        &["an-end-step-trigger-reads-a-creature-that-entered-under-your-control"],
    ),
    (
        M::FreerunningDamageUntallied,
        &["702.173", "702.173a"],
        &[
            "a-real-freerunning-spell-is-offered-only-after-assassin-combat-damage",
            "a-real-freerunning-spell-is-enabled-by-commander-combat-damage",
        ],
    ),
    (
        M::FreerunningIgnoresCommander,
        &["702.173a"],
        &["a-real-freerunning-spell-is-enabled-by-commander-combat-damage"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BatchTriggerPerEvent, "gx-core::trigger::test_entry"),
    (M::LifelinkPerRecipient, "gx-core::replace::lifelink"),
    (M::CreatureLeftUntallied, "gx-core::act::tally"),
    (M::AttackGroupLeaderOnly, "gx-core::trigger::group"),
    (M::BlockedGroupUnnamed, "gx-core::trigger"),
    (M::CreatureDiedControlledUntallied, "gx-core::act::tally"),
    (M::CreatureEnteredUntallied, "gx-core::act::tally"),
    (M::FreerunningDamageUntallied, "gx-core::act::tally"),
    (M::FreerunningIgnoresCommander, "gx-core::act::tally"),
];
