// group: CrLeftE + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_left_e`: a wrong engine of its own for
//! ids earlier batches left open because their only kill belonged to a
//! neighbour (#4806, the Left lines of #4837 and #4838). Each row names exactly
//! one id. All are engine points in `gx-core` behind
//! `gx_state::mutant::on("name")` (debug builds only).

group! {
    CrLeftE;
    /// "Whenever you attack with a creature" triggers for the first declared
    /// attacker only (CR 508.3c).
    AttacksWithOncePerCombat,
    /// A blocking creature stays one after the combat phase ends (CR 509.1g).
    BlockersOutlastCombat,
    /// A reselect lists the defenders' seats last to first (CR 508.7).
    ReselectListsLastFirst,
    /// A replacement of damage from a source judges the one the damage hits,
    /// not its source (CR 614.2).
    DamageSourceReadsRecipient,
    /// "Whenever this creature blocks" hears every blocker's declaration
    /// (CR 509.3a).
    BlocksThisHearsAnyBlocker,
    /// The triggers of the declaration of blockers wait for the next step
    /// before they go on the stack (CR 509.2a).
    BlockTriggersWaitForDamage,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttacksWithOncePerCombat, "attacks-with-a-creature-once-a-combat"),
    (M::BlockersOutlastCombat, "blockers-outlast-the-combat-phase"),
    (M::ReselectListsLastFirst, "reselect-lists-seats-last-first"),
    (M::DamageSourceReadsRecipient, "damage-source-filter-reads-the-recipient"),
    (M::BlocksThisHearsAnyBlocker, "blocks-this-hears-any-blocker"),
    (M::BlockTriggersWaitForDamage, "block-triggers-wait-for-damage"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttacksWithOncePerCombat,
        &["508.3c"],
        &["a-player-attacking-triggers-the-watchers-of-their-creatures"],
    ),
    (
        M::BlockersOutlastCombat,
        &["509.1g"],
        &["a-blocker-stops-blocking-as-the-combat-phase-ends"],
    ),
    (
        M::ReselectListsLastFirst,
        &["508.7"],
        &[
            "an-enchantment-making-an-attacking-token-asks-for-the-defender",
            "two-tokens-entering-attacking-choose-two-different-players",
        ],
    ),
    (
        M::DamageSourceReadsRecipient,
        &["614.2"],
        &["prevention-from-opponent-sources-only"],
    ),
    (
        M::BlocksThisHearsAnyBlocker,
        &["509.3"],
        &["a-block-trigger-waits-for-the-declaration"],
    ),
    (
        M::BlockTriggersWaitForDamage,
        &["509.2a"],
        &["a-block-trigger-waits-for-the-declaration"],
    ),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::AttacksWithOncePerCombat, "gx-core::trigger::program"),
    (M::BlockersOutlastCombat, "gx-core::control::combat"),
    (M::ReselectListsLastFirst, "gx-core::control::combat::reselect"),
    (M::DamageSourceReadsRecipient, "gx-core::replace"),
    (M::BlocksThisHearsAnyBlocker, "gx-core::trigger::program"),
    (M::BlockTriggersWaitForDamage, "gx-core::control::trigger"),
];
