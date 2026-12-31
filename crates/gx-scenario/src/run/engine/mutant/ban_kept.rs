// group: BanKept + HOMES + SCOPED + POINTS
//! Wrong engines for a ban on casting about a value its effect keeps, a name or a mana value (CR 101.2,
//! 608.2h, 611.2d), and for a number that a change of costs is counted by (CR 601.2f), docs/hld/16-scenarios.md, "Engine points". Compiled in a debug build only.

group! {
    BanKept;
    /// A ban on the spells with one mana value is on every spell (CR 202.3).
    KeptManaValueUnread,
    /// The names of a Room that is a creature count as its first one alone (CR 709.5).
    KeptNamesFirstOnly,
    /// A power, a tally of the turn or a kept number takes the pips of a cost change once (CR 601.2f).
    CostNumberTakenOnce,
    /// A cost change counts its controller's tally for the one of their opponents (CR 102.3).
    CostTallyReadsItsController,
    /// A cost change counted by speed reads it as 0 (CR 702.179f).
    CostSpeedNumberUnread,
    /// A cost change counted by the power of the host reads it as 0 (CR 208.1, 301.5).
    CostHostPowerUnread,
    /// A static size counted by speed reads it as 0 (CR 702.179f).
    SpeedStaticNumberUnread,
    /// A face-down spell fails a face-down cost filter (CR 708.2a, 708.4).
    FaceDownCostFilterUnread,
    /// A cost filter reading a keyword family reads none (CR 702.170, 601.2f).
    CostFilterFamilyUnread,
    /// A reduction with a floor takes the cost below it (CR 601.2f).
    AbilityCostFloorUnread,
    /// A floor raises a cost that is already zero (CR 601.2f, 118.5).
    AbilityCostFloorRaisesZero,
    /// A floored reduction is lost instead of taking its mana off first (CR 601.2f).
    AbilityCostFloorReductionLost,
    /// The floor of a reduction is met before a Phyrexian symbol is paid with mana (CR 107.4f, 601.2f).
    AbilityCostFloorForgetsPhyrexianMana,
    /// A power that counts an ability's cost is taken once (CR 601.2f, 208.1).
    AbilityCostNumberOnce,
    /// A {X} ability loses the reduction with a floor instead of carrying it to X (CR 601.2f, 107.3a).
    AbilityCostFloorXLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KeptManaValueUnread, "ban-of-a-mana-value-unread"),
    (M::CostNumberTakenOnce, "cost-number-taken-once"),
    (
        M::CostTallyReadsItsController,
        "cost-tally-reads-its-controller",
    ),
    (M::CostSpeedNumberUnread, "cost-speed-number-unread"),
    (M::CostHostPowerUnread, "cost-host-power-unread"),
    (M::SpeedStaticNumberUnread, "speed-static-number-unread"),
    (M::FaceDownCostFilterUnread, "face-down-cost-filter-unread"),
    (M::CostFilterFamilyUnread, "cost-filter-family-unread"),
    (M::AbilityCostFloorUnread, "ability-cost-floor-unread"),
    (M::AbilityCostFloorRaisesZero, "ability-cost-floor-raises-zero"),
    (M::AbilityCostFloorReductionLost, "ability-cost-floor-reduction-lost"),
    (
        M::AbilityCostFloorForgetsPhyrexianMana,
        "ability-cost-floor-forgets-phyrexian-mana",
    ),
    (M::AbilityCostNumberOnce, "ability-cost-number-once"),
    (M::AbilityCostFloorXLost, "ability-cost-floor-x-lost"),
];

/// The wrong lowering each variant turns on.
pub(super) const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::KeptNamesFirstOnly => Some("ban-of-names-keeps-the-first"),
        M::KeptManaValueUnread
        | M::CostNumberTakenOnce
        | M::CostTallyReadsItsController
        | M::CostSpeedNumberUnread
        | M::CostHostPowerUnread
        | M::SpeedStaticNumberUnread
        | M::FaceDownCostFilterUnread
        | M::CostFilterFamilyUnread
        | M::AbilityCostFloorUnread
        | M::AbilityCostFloorRaisesZero
        | M::AbilityCostFloorReductionLost
        | M::AbilityCostFloorForgetsPhyrexianMana
        | M::AbilityCostNumberOnce
        | M::AbilityCostFloorXLost => None,
    }
}

/// None is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KeptManaValueUnread,
        &["101.2"],
        &["a-real-creature-keeps-opponents-from-spells-of-the-mana-value-of-a-spell-cast"],
    ),
    (
        M::KeptNamesFirstOnly,
        &["101.2"],
        &["a-real-creature-returns-a-room-and-both-its-names-are-barred"],
    ),
    (
        M::CostNumberTakenOnce,
        &["601.2f"],
        &[
            "a-real-witch-leaves-a-spell-of-mana-value-three",
            "a-real-witch-makes-instants-of-mana-value-four-cheaper-by-its-power",
            "a-real-witch-sacrificed-for-mana-still-made-the-spell-cheaper",
            "a-real-sage-counts-the-power-it-has-with-the-spell-on-the-stack",
            "a-real-sage-with-power-below-zero-takes-nothing-off",
            "a-real-sage-with-power-below-zero-does-not-make-a-spell-payable",
            "a-real-fox-makes-equipment-cheaper-by-its-power",
            "a-real-fiend-counts-the-life-all-opponents-lost",
            "a-real-tree-counts-the-life-its-controller-gained",
            "a-real-heir-makes-red-spells-cheaper-for-the-turn",
            "a-real-heir-leaves-the-spells-of-the-next-turn",
            "a-real-heir-fixes-the-number-as-the-ability-resolves",
            "a-real-heir-of-peace-counts-the-life-gained",
        ],
    ),
    (
        M::CostTallyReadsItsController,
        &["601.2f"],
        &["a-real-fiend-counts-the-life-all-opponents-lost"],
    ),
    (
        M::CostSpeedNumberUnread,
        &["702.179f", "601.2f"],
        &["a-real-cost-less-by-speed-plain-ee89c719"],
    ),
    (
        M::CostHostPowerUnread,
        &["601.2f"],
        &["a-real-cost-less-by-equipped-power-plain-2802069f"],
    ),
    (
        M::SpeedStaticNumberUnread,
        &["702.179f"],
        &["a-real-cost-less-by-speed-plain-ee89c719"],
    ),
    (
        M::FaceDownCostFilterUnread,
        &["601.2f"],
        &["a-real-face-down-spell-costs-less-plain-ff4b9723"],
    ),
    (
        M::CostFilterFamilyUnread,
        &["601.2f"],
        &["a-real-adventure-permanent-costs-less-plain-06374e6d"],
    ),
    (
        M::AbilityCostFloorUnread,
        &["601.2f"],
        &["a-real-ability-cost-floor-plain-9d5917d5"],
    ),
    (
        M::AbilityCostFloorRaisesZero,
        &["601.2f", "602.2b"],
        &["a-real-ability-cost-floor-zero-not-raised-9d5917d5"],
    ),
    (
        M::AbilityCostFloorReductionLost,
        &["601.2f", "602.2b"],
        &["a-real-ability-cost-floor-orders-the-reductions-f398d222"],
    ),
    (
        M::AbilityCostFloorForgetsPhyrexianMana,
        &["601.2f"],
        &[
            "a-floor-counts-phyrexian-mana-leaves-a-third-mana",
            "a-floor-counts-phyrexian-mana-x-up-to-two",
        ],
    ),
    (
        M::AbilityCostNumberOnce,
        &["601.2f"],
        &["a-real-ability-cost-power-scale-f398d222"],
    ),
    (
        M::AbilityCostFloorXLost,
        &["601.2f", "602.2b"],
        &["a-real-ability-cost-floor-x-plain-9d5917d5"],
    ),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KeptManaValueUnread, "gx-core::control::cast::ban"),
    (M::KeptNamesFirstOnly, "gx-compile::effects::seat"),
    (M::CostNumberTakenOnce, "gx-core::control::cast::costmods"),
    (
        M::CostTallyReadsItsController,
        "gx-core::control::cast::costmods",
    ),
    (
        M::CostSpeedNumberUnread,
        "gx-core::control::cast::costmods::typed",
    ),
    (
        M::CostHostPowerUnread,
        "gx-core::control::cast::costmods::typed",
    ),
    (
        M::SpeedStaticNumberUnread,
        "gx-view::chars::scope::count::amount",
    ),
    (
        M::FaceDownCostFilterUnread,
        "gx-core::control::cast::costmods",
    ),
    (
        M::CostFilterFamilyUnread,
        "gx-core::control::cast::costmods",
    ),
    (
        M::AbilityCostFloorUnread,
        "gx-core::control::cast::costmods::abilities",
    ),
    (
        M::AbilityCostFloorRaisesZero,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::AbilityCostFloorReductionLost,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::AbilityCostFloorForgetsPhyrexianMana,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::AbilityCostNumberOnce,
        "gx-core::control::cast::costmods::abilities",
    ),
    (
        M::AbilityCostFloorXLost,
        "gx-core::control::activate::xcost",
    ),
];
