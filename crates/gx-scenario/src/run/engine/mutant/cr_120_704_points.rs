// group: Cr120704Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_120_704_points`: engine points for
//! the damage rules of CR 120 and the state-based action rules of CR 704
//! that only a store-rewriting or card-rewriting wrong engine still proved
//! after the earlier batches (#6230). Each variant turns on one
//! `gx_state::mutant` point, a wrong branch where the rule is carried out:
//! `DEAL_DAMAGE` and `DEAL_DAMAGE_EXCESS` in `gx-core::exec`; the damage
//! results of `gx-core::act`; the damage row's replacement and recording in
//! `gx-core::replace`; a damage trigger's amount in `gx-core::trigger`; the
//! combat damage of `gx-core::control::combat`; the check's repetition, a
//! Saga's hold and the commander return in `gx-core::control::sba`;
//! the candidates of `gx-view::sba_cand`. A variant that replaces a fixture
//! of the same mistake keeps that fixture's name and rows. Compiled in a
//! debug build only.

group! {
    Cr120704Points;
    /// Only a creature deals damage: a noncreature source's damage is 0
    /// (CR 120.2, 120.2b).
    NoncreatureSourceHarmless,
    /// Every creature deals combat damage equal to its toughness (CR 120.2a).
    CombatDamageIsToughness,
    /// Infect damage to a player gives one poison counter whatever the
    /// amount (CR 120.3b).
    InfectGivesOnePoison,
    /// Damage to a planeswalker removes one loyalty counter whatever the
    /// amount (CR 120.3c).
    PlaneswalkerDamageRemovesOne,
    /// Wither damage to a creature puts one -1/-1 counter whatever the
    /// amount (CR 120.3d).
    WitherOneCounter,
    /// The controller of a creature dealt excess damage is dealt the whole
    /// amount, not the excess (CR 120.4a).
    ExcessIsTheWholeAmount,
    /// Damage meets no replacement or prevention effect (CR 120.4b).
    DamageSkipsReplacement,
    /// A wither or infect source's -1/-1 counters are dealt as marked
    /// damage (CR 120.4c).
    WitherAsDamage,
    /// Damage has its results, but no damage event happens (CR 120.4d).
    DamageEventNotRecorded,
    /// Damage marked on a creature destroys it at once (CR 120.5).
    DamageDestroysAtOnce,
    /// Damage of 0 is dealt as 1 (CR 120.8, 614.7a, 603.2g).
    ZeroDamageIsDealt,
    /// A damage trigger's amount is all the damage dealt to the recipient in
    /// the batch, whatever its source (CR 120.9).
    DamageTriggerSumsAllSources,
    /// A pass that performed an action is not followed by another check
    /// before triggered abilities go on the stack (CR 704.3).
    SbaPassNotRepeated,
    /// A player at exactly 0 life does not lose (CR 704.5a).
    ZeroLifeSurvives,
    /// A copy in a graveyard stays there (CR 704.5e).
    CopyStaysInGraveyard,
    /// An Equipment attached to a land stays attached (CR 704.5n).
    EquipmentStaysOnLand,
    /// An attached creature goes to its owner's graveyard instead of
    /// becoming unattached (CR 704.5p).
    AttachedCreatureToGraveyard,
    /// Any triggered ability of a Saga holds it, not only a chapter ability
    /// (CR 704.5s).
    SagaHeldByAnyTrigger,
    /// A battle that is not a Siege waits for its own triggered abilities as
    /// a Siege does (CR 704.5w).
    BattleHeldLikeSiege,
    /// Any seat may protect a battle that is not a Siege (CR 704.5y).
    BattleProtectedByAnySeat,
    /// The Role SBA keeps the oldest Role per controller on a permanent
    /// instead of the newest (CR 704.5z).
    RoleKeepsOldest,
    /// The active seat decides whether a commander goes to the command zone,
    /// not its owner (CR 704.6d).
    CommanderReturnAsksActive,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NoncreatureSourceHarmless, "noncreature-source-harmless"),
    (M::CombatDamageIsToughness, "combat-damage-is-toughness"),
    (M::InfectGivesOnePoison, "infect-gives-one-poison"),
    (M::PlaneswalkerDamageRemovesOne, "planeswalker-damage-removes-one"),
    (M::WitherOneCounter, "wither-one-counter"),
    (M::ExcessIsTheWholeAmount, "excess-is-the-whole-amount"),
    (M::DamageSkipsReplacement, "damage-skips-replacement"),
    (M::WitherAsDamage, "wither-as-damage"),
    (M::DamageEventNotRecorded, "damage-event-not-recorded"),
    (M::DamageDestroysAtOnce, "damage-destroys-at-once"),
    (M::ZeroDamageIsDealt, "zero-damage-is-dealt"),
    (M::DamageTriggerSumsAllSources, "damage-trigger-sums-all-sources"),
    (M::SbaPassNotRepeated, "sba-pass-not-repeated"),
    (M::ZeroLifeSurvives, "zero-life-survives"),
    (M::CopyStaysInGraveyard, "copy-stays-in-graveyard"),
    (M::EquipmentStaysOnLand, "equipment-stays-on-land"),
    (M::AttachedCreatureToGraveyard, "attached-creature-to-graveyard"),
    (M::SagaHeldByAnyTrigger, "saga-held-by-any-trigger"),
    (M::BattleHeldLikeSiege, "battle-held-like-siege"),
    (M::BattleProtectedByAnySeat, "battle-protected-by-any-seat"),
    (M::RoleKeepsOldest, "role-keeps-oldest"),
    (M::CommanderReturnAsksActive, "commander-return-asks-active"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (the rows of the fixtures they replace).
pub const ALL: &[(M, &[&str])] = &[
    (M::NoncreatureSourceHarmless, &["120.2", "120.2b"]),
    (M::ExcessIsTheWholeAmount, &["120.4a"]),
    (M::WitherAsDamage, &["120.4c"]),
    (M::DamageDestroysAtOnce, &["120.5"]),
    (M::ZeroDamageIsDealt, &["120.8"]),
    (M::ZeroDamageIsDealt, &["614.7a", "603.2g"]),
    (M::RoleKeepsOldest, &["704.5z"]),
];

/// The scenario that cites most of CR 120.4's parts.
const DAMAGE_SCN: &str = "damage-to-a-creature-does-not-destroy-it-until-the-check";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CombatDamageIsToughness,
        &["120.2a"],
        &["combat-damage-is-the-sources-power"],
    ),
    (M::InfectGivesOnePoison, &["120.3b"], &[DAMAGE_SCN]),
    (
        M::PlaneswalkerDamageRemovesOne,
        &["120.3c"],
        &["damage-to-a-real-planeswalker-removes-its-loyalty"],
    ),
    (M::WitherOneCounter, &["120.3d"], &[DAMAGE_SCN]),
    (M::DamageSkipsReplacement, &["120.4b"], &[DAMAGE_SCN]),
    (M::DamageEventNotRecorded, &["120.4d"], &[DAMAGE_SCN]),
    (
        M::DamageTriggerSumsAllSources,
        &["120.9"],
        &["a-damage-trigger-reads-only-its-own-sources-damage"],
    ),
    (
        M::SbaPassNotRepeated,
        &["704.3", "704.5f", "704.5b"],
        &[
            "state-based-actions-are-checked-again-until-none-apply",
            "a-real-creature-that-lost-its-counters-instead-of-being-destroyed-dies-as-a-0-0",
            "a-real-instant-that-replaced-a-loss-draws-from-an-empty-library-and-the-player-loses",
        ],
    ),
    (M::ZeroLifeSurvives, &["704.5a"], &["zero-life-loses"]),
    (
        M::CopyStaysInGraveyard,
        &["704.5e"],
        &["a-spell-copy-ceases-off-the-stack"],
    ),
    (
        M::EquipmentStaysOnLand,
        &["704.5n"],
        &["equipment-on-a-non-creature-falls-off"],
    ),
    (
        M::AttachedCreatureToGraveyard,
        &["704.5p"],
        &["an-attached-creature-becomes-unattached"],
    ),
    (
        M::SagaHeldByAnyTrigger,
        &["704.5s"],
        &["a-sagas-non-chapter-trigger-on-the-stack-does-not-keep-it"],
    ),
    (
        M::BattleHeldLikeSiege,
        &["704.5w"],
        &["non-siege-battle-at-zero-defense-bins-despite-trigger"],
    ),
    (
        M::BattleProtectedByAnySeat,
        &["704.5y"],
        &["non-siege-battle-illegal-protector-fixes"],
    ),
    (
        M::CommanderReturnAsksActive,
        &["704.6d"],
        &["commander-dies-owner-returns-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NoncreatureSourceHarmless, "gx-core::exec"),
    (M::CombatDamageIsToughness, "gx-core::control::combat"),
    (M::InfectGivesOnePoison, "gx-core::act"),
    (M::PlaneswalkerDamageRemovesOne, "gx-core::act"),
    (M::WitherOneCounter, "gx-core::act"),
    (M::ExcessIsTheWholeAmount, "gx-core::exec"),
    (M::DamageSkipsReplacement, "gx-core::replace"),
    (M::WitherAsDamage, "gx-core::act"),
    (M::DamageEventNotRecorded, "gx-core::replace"),
    (M::DamageDestroysAtOnce, "gx-core::act"),
    (M::ZeroDamageIsDealt, "gx-core::exec"),
    (M::DamageTriggerSumsAllSources, "gx-core::trigger"),
    (M::SbaPassNotRepeated, "gx-core::control::sba"),
    (M::ZeroLifeSurvives, "gx-view::sba_cand"),
    (M::CopyStaysInGraveyard, "gx-view::sba_cand"),
    (M::EquipmentStaysOnLand, "gx-view::sba_cand"),
    (M::AttachedCreatureToGraveyard, "gx-view::sba_cand"),
    (M::SagaHeldByAnyTrigger, "gx-core::control::sba"),
    (M::BattleHeldLikeSiege, "gx-view::sba_cand"),
    (M::BattleProtectedByAnySeat, "gx-view::sba_cand"),
    (M::RoleKeepsOldest, "gx-view::sba_cand"),
    (M::CommanderReturnAsksActive, "gx-core::control::sba"),
];
