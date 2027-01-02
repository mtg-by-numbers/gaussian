// group: EngDistinctIf + HOMES + SCOPED + POINTS
//! Wrong engines for an intervening "if" on how many different values a set has, and on an
//! opponent's poison counters, and for the amount a damage event must have (CR 603.4, 205.2a,
//! 208.1, 122.1f, 510.2).

group! {
    EngDistinctIf;
    /// The objects are counted, not their different powers or names (wrong, CR 208.1, 201.2).
    DistinctIfCountsObjects,
    /// "If an opponent has three or more poison counters" reads the controller (wrong, CR 102.2).
    OpponentPoisonIfReadsYou,
    /// "Is dealt 3 or more damage" asks it of each source alone (wrong, CR 510.2, 603.2c).
    EventDamageReadsOneSource,
    /// A trigger on removed counters reads the damage, not the counters there were (wrong, CR 120.3c).
    RemovedCountersAreTheDamage,
    /// An effect's removal says the number it asked for, not the number there was.
    RemovedCountersAreTheAsked,
    /// Counters two sources take off at once trigger "one or more" twice (wrong, CR 603.2c).
    RemovalsAtOnceTriggerEach,
    /// The toughness damage is compared with is read once the damage has done what it does (wrong, CR 120.4b).
    DamagedToughnessReadAfter,
    /// Any damage is as much as the toughness (wrong, CR 603.2).
    DamageAgainstToughnessUnread,
    /// What an effect keeps to add to damage is not read (wrong, CR 614.1a).
    KeptDamageBonusUnread,
}

/// Engine point names.
pub const POINTS: &[(M, &str)] = &[
    (M::DistinctIfCountsObjects, "distinct-if-counts-objects"),
    (M::OpponentPoisonIfReadsYou, "opponent-poison-if-reads-you"),
    (M::EventDamageReadsOneSource, "event-damage-reads-one-source"),
    (M::RemovedCountersAreTheDamage, "removed-counters-are-the-damage"),
    (M::RemovedCountersAreTheAsked, "removed-counters-are-the-asked"),
    (M::RemovalsAtOnceTriggerEach, "removals-at-once-trigger-each"),
    (M::DamagedToughnessReadAfter, "damaged-toughness-read-after"),
    (M::DamageAgainstToughnessUnread, "damage-against-toughness-unread"),
    (M::KeptDamageBonusUnread, "kept-damage-bonus-unread"),
];

/// No rule-wide mutants.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each kills.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DistinctIfCountsObjects,
        &["603.4"],
        &[
            "a-real-coven-ability-needs-three-different-powers-not-three-creatures",
            "a-real-land-counts-the-names-of-lands-not-the-lands",
        ],
    ),
    (
        M::OpponentPoisonIfReadsYou,
        &["603.4", "207.2c"],
        &[
            "a-real-enters-ability-asks-for-an-opponent-with-three-poison-counters",
            "a-real-enters-ability-does-not-read-its-controllers-own-poison",
        ],
    ),
    (
        M::DamagedToughnessReadAfter,
        &["120.4b"],
        &["damage-as-great-as-a-creatures-toughness-draws-a-card"],
    ),
    (
        M::DamageAgainstToughnessUnread,
        &["120.4b"],
        &["damage-less-than-a-creatures-toughness-draws-no-card"],
    ),
    (
        M::KeptDamageBonusUnread,
        &["614.1a"],
        &["a-creature-adds-x-to-the-damage-of-its-controllers-sources"],
    ),
    (
        M::EventDamageReadsOneSource,
        &["608.2h"],
        &["a-real-creature-dealt-three-damage-by-two-sources-at-once"],
    ),
    (
        M::RemovedCountersAreTheDamage,
        &["608.2h"],
        &["a-real-planeswalker-loses-no-more-loyalty-than-it-has"],
    ),
    (
        M::RemovedCountersAreTheAsked,
        &["608.2h"],
        &["a-real-planeswalker-deals-only-as-much-as-an-effect-took-off-it"],
    ),
    (
        M::RemovalsAtOnceTriggerEach,
        &["608.2h"],
        &["a-real-planeswalker-hit-by-two-attackers-triggers-once"],
    ),
];

/// Module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::DistinctIfCountsObjects,
        "gx-core::trigger::cond::distinct",
    ),
    (
        M::OpponentPoisonIfReadsYou,
        "gx-core::trigger::cond::some_player",
    ),
    (M::DamagedToughnessReadAfter, "gx-core::trigger::dmgtrig"),
    (M::DamageAgainstToughnessUnread, "gx-core::trigger::dmgtrig"),
    (M::KeptDamageBonusUnread, "gx-core::replace::body"),
    (
        M::EventDamageReadsOneSource,
        "gx-core::trigger::cond::damage",
    ),
    (M::RemovedCountersAreTheDamage, "gx-core::replace::counters"),
    (M::RemovedCountersAreTheAsked, "gx-core::exec::seat_ops"),
    (
        M::RemovalsAtOnceTriggerEach,
        "gx-core::trigger::last_removed",
    ),
];
