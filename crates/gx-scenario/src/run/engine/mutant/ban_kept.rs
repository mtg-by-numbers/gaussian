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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KeptManaValueUnread, "ban-of-a-mana-value-unread"),
    (M::CostNumberTakenOnce, "cost-number-taken-once"),
    (
        M::CostTallyReadsItsController,
        "cost-tally-reads-its-controller",
    ),
];

/// The wrong lowering each variant turns on.
pub(super) const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::KeptNamesFirstOnly => Some("ban-of-names-keeps-the-first"),
        M::KeptManaValueUnread | M::CostNumberTakenOnce | M::CostTallyReadsItsController => None,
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
];
