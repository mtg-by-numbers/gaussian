// group: EngTriggerCounters + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_trigger_counters`: an engine point for
//! a trigger whose subject is named by its counters (CR 603.2, 122.1), a wrong
//! branch behind `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngTriggerCounters;
    /// A trigger's subject is tested with no counters read: "a creature with
    /// a +1/+1 counter on it" never matches (CR 122.1, 603.10a).
    TriggerSubjectCountersUnread,
    /// A combat damage trigger's source is tested with no counters read
    /// (CR 122.1, 510.2).
    DamageSourceCountersUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::TriggerSubjectCountersUnread,
        "trigger-subject-counters-unread",
    ),
    (M::DamageSourceCountersUnread, "damage-source-counters-unread"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TriggerSubjectCountersUnread,
        &["122"],
        &[
            "a-real-dies-trigger-counts-the-counters-the-creature-had",
            "a-real-attack-trigger-counts-the-counters-of-the-attacker",
        ],
    ),
    (
        M::DamageSourceCountersUnread,
        &["122"],
        &["a-real-combat-damage-trigger-counts-the-counters-of-the-damaging-creature"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TriggerSubjectCountersUnread, "gx-core::trigger"),
    (M::DamageSourceCountersUnread, "gx-core::trigger"),
];
