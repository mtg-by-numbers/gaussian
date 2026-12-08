//! `gx-scenario::run::engine::mutant::rules_scn_702_trig_b`: engine points for
//! the trigger keywords poisonous, annihilator, battle cry, ingest, afterlife
//! and fabricate (CR 702.70, 702.86, 702.91, 702.115, 702.135, 702.123). A variant is a
//! one-line wrong branch in `gx-view` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    RulesScn702TrigB;
    /// A card lists only its first triggered ability, so a creature with
    /// several instances of one keyword triggers once (wrong, CR 702.43b, 702.45b,
    /// 702.70b, 702.86b, 702.91b, 702.115b, 702.123b, 702.130b, 702.135b).
    OnlyFirstInstanceTriggers,
    /// Triggers on damage dealt are never listed (wrong, CR 702.70a, 702.115a).
    DamageTriggersNeverListed,
    /// Triggers on a creature attacking are never listed (wrong, CR 702.86a).
    AttackTriggersNeverListed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OnlyFirstInstanceTriggers, "second-instance-trigger-unlisted"),
    (M::DamageTriggersNeverListed, "damage-trigger-unlisted"),
    (M::AttackTriggersNeverListed, "attack-trigger-unlisted"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OnlyFirstInstanceTriggers,
        &[
            "702.43b", "702.45b", "702.70b", "702.86b", "702.91", "702.91b", "702.115b", "702.123",
            "702.123b", "702.130b", "702.135", "702.135b",
        ],
        &[
            "two-bushido-instances-each-trigger-separately",
            "two-modular-instances-each-trigger-separately",
            "two-poisonous-instances-each-trigger-separately",
            "two-annihilator-instances-each-trigger-separately",
            "two-battle-cry-instances-each-trigger-separately",
            "two-ingest-instances-each-trigger-separately",
            "two-fabricate-instances-each-trigger-separately",
            "two-afterlife-instances-each-trigger-separately",
            "two-afflict-instances-each-trigger-separately",
        ],
    ),
    (
        M::DamageTriggersNeverListed,
        &["702.70", "702.70a", "702.115", "702.115a"],
        &[
            "a-poisonous-creature-gives-poison-with-combat-damage",
            "an-ingest-creature-exiles-the-top-card-of-the-library",
        ],
    ),
    (
        M::AttackTriggersNeverListed,
        &["702.86", "702.86a"],
        &["an-annihilator-creature-makes-the-defender-sacrifice"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OnlyFirstInstanceTriggers, "gx-view::trig_index"),
    (M::DamageTriggersNeverListed, "gx-view::trig_index"),
    (M::AttackTriggersNeverListed, "gx-view::trig_index"),
];
