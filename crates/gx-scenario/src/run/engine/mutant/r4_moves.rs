//! `gx-scenario::run::engine::mutant::r4_moves`: engine points for exert
//! (CR 701.43b, 701.43c, 701.10g). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    R4Moves;
    /// Exerting a permanent that is not tapped does nothing (CR 701.43b).
    ExertUntappedIgnored,
    /// Exerting an already exerted permanent removes the mark instead of
    /// letting both effects expire together (CR 701.43b).
    ExertTwiceCancels,
    /// An object that is not on the battlefield can be exerted (CR 701.43c).
    ExertOffBattlefield,
    /// Declining the optional exert attack cost still exerts (CR 701.43d, 508.1g).
    ExertAttackAlwaysFires,
    /// Exerting on attack skips the untap lock (CR 701.43d, 701.43a).
    ExertAttackSkipsUntapLock,
    /// Exerting on attack drops the linked trigger (CR 701.43d, 607.2h).
    ExertAttackNoLinkedTrigger,
    /// An attacker that did not exert pends the linked trigger when another
    /// attacker exerted (CR 607.2h).
    ExertLinkedTriggerForEveryAttacker,
    /// Exerting as an activation cost makes no mark, so the permanent untaps
    /// as usual (CR 701.43a, 602.2b).
    ExertCostLeavesNoMark,
    /// Doubling the damage a source would deal adds the factor instead of
    /// multiplying by it (CR 701.10g).
    DamageDoubleAdds,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExertUntappedIgnored, "exert-untapped-ignored"),
    (M::ExertTwiceCancels, "exert-twice-cancels"),
    (M::ExertOffBattlefield, "exert-off-battlefield"),
    (M::ExertAttackAlwaysFires, "exert-attack-always-fires"),
    (M::ExertAttackSkipsUntapLock, "exert-attack-skips-untap-lock"),
    (M::ExertAttackNoLinkedTrigger, "exert-attack-no-linked-trigger"),
    (M::ExertLinkedTriggerForEveryAttacker, "exert-linked-trigger-for-every-attacker"),
    (M::ExertCostLeavesNoMark, "exert-cost-leaves-no-mark"),
    (M::DamageDoubleAdds, "damage-double-adds-two"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExertUntappedIgnored,
        &["701.43b"],
        &["exerting-an-untapped-permanent-twice-expires-together"],
    ),
    (
        M::ExertTwiceCancels,
        &["701.43b"],
        &["exerting-an-untapped-permanent-twice-expires-together"],
    ),
    (
        M::ExertOffBattlefield,
        &["701.43c"],
        &["an-object-off-the-battlefield-cannot-be-exerted"],
    ),
    (
        M::ExertAttackAlwaysFires,
        &["701.43d"],
        &["a-real-creature-may-exert-as-it-attacks"],
    ),
    (
        M::ExertAttackSkipsUntapLock,
        &["701.43d"],
        &["a-real-creature-may-exert-as-it-attacks"],
    ),
    (
        M::ExertAttackNoLinkedTrigger,
        &["701.43d"],
        &["a-real-creature-may-exert-as-it-attacks"],
    ),
    (
        M::ExertLinkedTriggerForEveryAttacker,
        &["607.2h"],
        &["a-linked-trigger-follows-only-the-attacker-that-exerted"],
    ),
    (
        M::ExertCostLeavesNoMark,
        &["701.43a"],
        &[
            "a-real-creature-exerts-itself-as-an-activation-cost",
            "a-real-land-exerts-itself-as-part-of-its-mana-ability-cost",
        ],
    ),
    (
        M::DamageDoubleAdds,
        &["701.10g"],
        &["doubling-the-damage-a-source-would-deal-replaces-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExertUntappedIgnored, "gx-core::exec::status"),
    (M::ExertTwiceCancels, "gx-core::exec::status"),
    (M::ExertOffBattlefield, "gx-core::exec::status"),
    (M::ExertAttackAlwaysFires, "gx-core::control::combat::exert"),
    (M::ExertAttackSkipsUntapLock, "gx-core::control::combat::exert"),
    (M::ExertAttackNoLinkedTrigger, "gx-core::control::combat::exert"),
    (M::ExertLinkedTriggerForEveryAttacker, "gx-core::control::combat::exert"),
    (M::ExertCostLeavesNoMark, "gx-core::control::activate::costs"),
    (M::DamageDoubleAdds, "gx-core::replace::damage_amount"),
];
