// group: CausedRules + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::caused_rules`: wrong engines for what an effect can't cause a player to do (CR
//! 101.2, 614.17), for equip abilities activated at any time (702.6a) for power-up abilities used again
//! (702.193a) and for exhaust abilities as though they had not been activated (702.177a).

group! {
    CausedRules;
    /// Equip stays an ability for the own main phase (wrong, CR 702.6a, 101.2).
    EquipAnyTimeUnread,
    /// The freedom of equip abilities is of every ability for the own main phase (wrong, CR 702.6a).
    EquipFreedomIsOfEveryAbility,
    /// No rule gives a power-up ability another use (wrong, CR 702.193a, 101.1).
    PowerUpAgainUnread,
    /// However many rules give another use, there is one more (wrong, CR 702.193a, 101.1).
    PowerUpAgainOnlyOnce,
    /// No rule gives a spent exhaust ability back (wrong, CR 702.177a, 101.1).
    ExhaustUnusedUnread,
    /// An exhaust ability that is begun is not counted (wrong, CR 702.177b).
    ExhaustBegunUncounted,
    /// One that is a mana ability is not (wrong, CR 702.177b, 605.3b).
    ExhaustManaAbilityUncounted,
    /// A rule that holds under several conditions asks the first alone (wrong, CR 611.3a).
    RuleAsksItsFirstConditionAlone,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EquipAnyTimeUnread, "equip-any-time-unread"),
    (
        M::EquipFreedomIsOfEveryAbility,
        "equip-freedom-is-of-every-ability",
    ),
    (M::PowerUpAgainUnread, "power-up-again-unread"),
    (M::PowerUpAgainOnlyOnce, "power-up-again-only-once"),
    (M::ExhaustUnusedUnread, "exhaust-unused-unread"),
    (M::ExhaustBegunUncounted, "exhaust-begun-uncounted"),
    (M::ExhaustManaAbilityUncounted, "exhaust-mana-ability-uncounted"),
    (
        M::RuleAsksItsFirstConditionAlone,
        "rule-asks-its-first-condition-alone",
    ),
];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::EquipAnyTimeUnread
        | M::EquipFreedomIsOfEveryAbility
        | M::PowerUpAgainUnread
        | M::PowerUpAgainOnlyOnce
        | M::ExhaustUnusedUnread
        | M::ExhaustBegunUncounted
        | M::ExhaustManaAbilityUncounted
        | M::RuleAsksItsFirstConditionAlone => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EquipAnyTimeUnread,
        &["101.1"],
        &[
            "a-real-equipment-moves-in-the-turn-of-an-opponent",
            "a-real-equipment-stays-once-the-creature-with-the-freedom-is-gone",
            "a-real-equip-ability-given-to-an-equipment-has-the-freedom-too",
        ],
    ),
    (
        M::EquipFreedomIsOfEveryAbility,
        &["101.1"],
        &["a-real-ability-for-the-own-main-phase-has-no-freedom-from-equip"],
    ),
    (
        M::PowerUpAgainUnread,
        &["702.193a"],
        &[
            "a-real-hero-lets-each-power-up-of-its-side-be-used-twice",
            "a-real-hero-that-is-gone-gives-no-second-power-up",
        ],
    ),
    (
        M::PowerUpAgainOnlyOnce,
        &["702.193a"],
        &["two-real-heroes-let-a-power-up-be-used-three-times"],
    ),
    (M::ExhaustUnusedUnread, &["702.177a"], &["a-real-creature-lets-its-player-use-one-spent-exhaust-ability-in-each-turn-of-theirs", "a-real-exhaust-mana-ability-never-used-pays-for-a-spent-exhaust-ability",
            "a-real-exhaust-mana-ability-begun-takes-back-the-use-of-every-spent-one"]),
    (M::ExhaustBegunUncounted, &["702.177b"], &["a-real-creature-lets-its-player-use-one-spent-exhaust-ability-in-each-turn-of-theirs"]),
    (M::ExhaustManaAbilityUncounted, &["702.177b"], &["a-real-exhaust-mana-ability-begun-takes-back-the-use-of-every-spent-one"]),
    (
        M::RuleAsksItsFirstConditionAlone,
        &["702.177b"],
        &["a-real-creature-lets-its-player-use-one-spent-exhaust-ability-in-each-turn-of-theirs"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EquipAnyTimeUnread, "gx-core::control::activate"),
    (
        M::EquipFreedomIsOfEveryAbility,
        "gx-core::control::activate",
    ),
    (M::PowerUpAgainUnread, "gx-core::control::activate"),
    (M::PowerUpAgainOnlyOnce, "gx-core::control::activate"),
    (M::ExhaustUnusedUnread, "gx-core::control::activate"),
    (M::ExhaustBegunUncounted, "gx-core::control::activate"),
    (M::ExhaustManaAbilityUncounted, "gx-core::control::activate"),
    (
        M::RuleAsksItsFirstConditionAlone,
        "gx-core::control::player_rules",
    ),
];
