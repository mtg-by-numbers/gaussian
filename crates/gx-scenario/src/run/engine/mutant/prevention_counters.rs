// group: PreventionCounters + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::prevention_counters`: the engine points ([`POINTS`]) of a static prevention whose
//! additional effect changes the damaged permanent's +1/+1 counters (issue
//! 2726; CR 615.1, 615.5, 122.1).

group! {
    PreventionCounters;
    /// The counters are left out: the damage is prevented and
    /// no counter changes (wrong, CR 615.5).
    CountersDropped,
    /// A removal takes one counter for each 1 damage, not one for the event
    /// (wrong, CR 615.5).
    RemovalOneForEachDamage,
    /// A putting rider puts one counter for the event, not one for each 1
    /// damage prevented (wrong, CR 615.5).
    PutOnePerEvent,
    /// A removal rider skips damage that can't be prevented, though the
    /// replacement still applies to it (wrong, CR 615.12, 615.5).
    UnpreventableSkipped,
    /// Damage that can't be prevented counts as damage "prevented this way"
    /// (wrong, CR 615.12, 615.5).
    UnpreventableCounted,
    /// Each simultaneous source takes its own counter (wrong, CR 615.5).
    OneChangePerSource,
    /// Each simultaneous source takes its own shield counter (wrong, CR 122.1c, 615.13).
    ShieldPerSource,
    /// A static prevention with something that follows it is not ordered
    /// against protection: protection applies and nobody is asked (wrong,
    /// CR 616.1, 702.16e). A shield still is.
    ShieldsOnlyOrdered,
    /// A shield counter's prevention is not ordered against protection:
    /// protection applies and nobody is asked (wrong, CR 616.1, 122.1c).
    ShieldCounterNotOrdered,
    /// The counters a prevention puts name no player, so the controller of the
    /// permanent is heard as the one who puts them (wrong, CR 109.5, 615.5).
    NamesNoPutter,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CountersDropped, "prevention-counters-dropped"),
    (
        M::RemovalOneForEachDamage,
        "prevention-rider-once-for-each-damage",
    ),
    (
        M::PutOnePerEvent,
        "prevention-rider-one-per-event",
    ),
    (
        M::UnpreventableSkipped,
        "prevention-rider-skipped-when-unpreventable",
    ),
    (M::UnpreventableCounted, "unpreventable-counts-as-prevented"),
    (M::OneChangePerSource, "prevention-rider-per-source"),
    (M::ShieldPerSource, "shield-counter-per-source"),
    (M::ShieldsOnlyOrdered, "protection-orders-shields-only"),
    (M::ShieldCounterNotOrdered, "protection-passes-over-shield-counter"),
    (M::NamesNoPutter, "prevention-counters-name-no-putter"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountersDropped,
        &["615.5"],
        &[
            "a-real-self-prevention-takes-one-counter-whatever-the-damage",
            "a-real-prevention-puts-a-counter-for-each-damage-on-other-creatures-you-control",
        ],
    ),
    (
        M::RemovalOneForEachDamage,
        &["615.5"],
        &["a-real-self-prevention-takes-one-counter-whatever-the-damage"],
    ),
    (
        M::PutOnePerEvent,
        &["615.5"],
        &[
            "a-real-prevention-puts-a-counter-for-each-damage-on-other-creatures-you-control",
            "a-real-equipment-prevention-puts-counters-on-the-equipped-creature",
        ],
    ),
    (
        M::UnpreventableSkipped,
        &["615.12"],
        &[
            "a-real-self-prevention-still-takes-its-counter-from-unpreventable-damage",
            "damage-that-cant-be-prevented-still-puts-that-many-counters",
            "damage-that-cant-be-prevented-still-removes-that-many-counters",
            "damage-that-cant-be-prevented-still-mills-twice-that-many-cards",
            "damage-that-cant-be-prevented-still-mills-each-opponent",
            "damage-that-cant-be-prevented-still-puts-the-counters-of-a-made-prevention",
        ],
    ),
    (
        M::UnpreventableCounted,
        &["615.12"],
        &["nothing-follows-damage-prevented-this-way-when-none-can-be"],
    ),
    (
        M::OneChangePerSource,
        &["615.5"],
        &["a-real-self-prevention-takes-one-counter-from-two-simultaneous-sources"],
    ),
    (
        M::ShieldPerSource,
        &["122.1c"],
        &["a-shield-counter-takes-one-counter-from-two-simultaneous-sources"],
    ),
    (
        M::ShieldsOnlyOrdered,
        &["616.1", "616.1f"],
        &[
            "protection-and-its-own-prevention-put-its-own-first",
            "protection-and-its-own-prevention-put-protection-first",
            "two-creatures-hit-together-choose-in-turn-order",
        ],
    ),
    (
        M::ShieldCounterNotOrdered,
        &["616.1", "616.1f"],
        &[
            "protection-and-a-shield-counter-put-the-shield-first",
            "protection-and-a-shield-counter-put-protection-first",
        ],
    ),
    (
        M::NamesNoPutter,
        &["615.5"],
        &["the-counters-a-made-prevention-puts-are-put-by-its-controller"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountersDropped, "gx-core::replace"),
    (M::RemovalOneForEachDamage, "gx-core::replace"),
    (M::PutOnePerEvent, "gx-core::replace"),
    (M::UnpreventableSkipped, "gx-core::replace"),
    (M::UnpreventableCounted, "gx-core::replace"),
    (M::OneChangePerSource, "gx-core::replace"),
    (M::ShieldPerSource, "gx-core::replace"),
    (M::ShieldsOnlyOrdered, "gx-core::replace"),
    (M::ShieldCounterNotOrdered, "gx-core::replace"),
    (M::NamesNoPutter, "gx-core::replace"),
];
