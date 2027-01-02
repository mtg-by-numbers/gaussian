// group: EngEvidence + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_evidence`: engine points for collect evidence
//! (CR 701.59a) and for a forage that pays a cost (CR 701.61a). Each is a wrong branch in `gx-core::control::activate::costs::evidence` or in
//! its lowering, behind `gx_state::mutant::on("name")` or `toggle::on("name")`; debug builds
//! only.

group! {
    EngEvidence;
    /// Each exiled card counts one toward the total, not its mana value (wrong, CR 701.59a).
    EvidenceCountsCards,
    /// A spell knows nothing of the card its cost showed (wrong, CR 608.2h).
    ShownCardUnread,
    /// A spell reading a shown card's power uses its cast-time power instead of its live power in hand (wrong, CR 604.3, 608.2h).
    ShownCardLivePowerUnread,
    /// A spell reading a shown card's power that left the hand after its power changed uses its cast-time power instead of its power immediately before leaving (wrong, CR 608.2h).
    ShownCardLkiUsesCastPower,
    /// A spell reading the power of a creature chosen for its cost that then left uses its cast-time power (wrong, CR 608.2h).
    ChosenCreatureKeepsCastPower,
    /// Any card in exile is a warped card that the player owns (wrong, CR 702.185b).
    AnyExiledCardIsWarped,
    /// No trigger hears that a player collected evidence (wrong, CR 701.59a, 603.2).
    EvidenceCollectedUnheard,
    /// No trigger hears that a player foraged to pay a cost (wrong, CR 701.61a, 603.2).
    ForageUnheard,
    /// Evidence X takes cards for one more than the X that its player picked (wrong, CR 701.59a, 107.3f).
    EvidenceXAsksOneMore,
    /// No trigger hears that a player collected evidence 0 with no card (wrong, CR 701.59a).
    EvidenceOfNoCardUnheard,
    /// A cost that may be paid so many times is paid more often (wrong, CR 118.12).
    PayTimesUnbounded,
    /// A "when you do" is not about the player of its first trigger's event (wrong, CR 603.12, 603.2).
    ReflexiveNamesNoPlayer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EvidenceCountsCards, "evidence-counts-cards"),
    (M::ShownCardUnread, "shown-card-unread"),
    (M::ShownCardLivePowerUnread, "shown-card-live-power-unread"),
    (M::ShownCardLkiUsesCastPower, "shown-card-lki-uses-cast-power"),
    (M::ChosenCreatureKeepsCastPower, "chosen-creature-keeps-cast-power"),
    (M::AnyExiledCardIsWarped, "any-exiled-card-is-warped"),
    (M::EvidenceCollectedUnheard, "evidence-collected-unheard"),
    (M::ForageUnheard, "forage-unheard"),
    (M::EvidenceXAsksOneMore, "evidence-x-asks-one-more"),
    (M::EvidenceOfNoCardUnheard, "evidence-of-no-card-unheard"),
    (M::PayTimesUnbounded, "pay-times-unbounded"),
    (M::ReflexiveNamesNoPlayer, "reflexive-names-no-player"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EvidenceXAsksOneMore,
        &["701.59a"],
        &[
            "a-real-trigger-asks-for-evidence-x-with-one-card-that-is-enough",
            "evidence-of-zero-takes-no-card-of-a-graveyard-that-has-some",
        ],
    ),
    (
        M::EvidenceOfNoCardUnheard,
        &["701.59a"],
        &["evidence-of-zero-is-collected-from-an-empty-graveyard"],
    ),
    (
        M::ReflexiveNamesNoPlayer,
        &["608.2d"],
        &["a-real-when-you-do-is-about-the-player-who-was-dealt-damage"],
    ),
    (
        M::PayTimesUnbounded,
        &["118.12"],
        &[
            "a-real-attack-asks-to-pay-with-lands-up-to-three-times",
            "a-real-trigger-paid-twice-of-three-times-chooses-two-modes-once",
        ],
    ),
    (
        M::EvidenceCountsCards,
        &["701.59a", "701.59b"],
        &[
            "a-real-artifact-collects-evidence-and-each-opponent-gives-something-or-loses-life",
            "a-real-artifact-takes-two-of-four-cards-and-asks-for-evidence-it-can-count",
            "a-real-attack-trigger-offers-its-evidence-and-takes-no-card-when-declined",
            "a-real-collect-evidence-exiles-graveyard-cards-of-enough-mana-value",
            "a-real-creature-gives-up-four-tokens-that-evidence-made",
            "a-real-creature-spell-collects-exactly-its-evidence-and-its-trigger-knows",
            "a-real-evidence-ability-is-no-longer-offered-once-a-card-has-left-the-graveyard",
            "a-real-land-is-a-creature-while-the-evidence-taker-stays-tapped",
            "a-real-land-stops-being-a-creature-as-the-evidence-taker-untaps",
            "a-real-search-with-evidence-finds-a-creature-or-any-land",
            "a-real-second-ability-collects-exactly-its-total-and-reads-the-type-as-it-resolves",
            "a-real-second-ability-of-no-detective-is-offered-and-does-nothing",
            "a-real-sorcery-speed-evidence-ability-is-not-offered-one-below-its-total",
            "a-real-sorcery-speed-evidence-ability-is-not-offered-over-a-spell",
            "a-real-sorcery-with-evidence-takes-the-greatest-of-each-opponent",
            "a-real-tap-and-evidence-ability-keeps-its-target-when-the-graveyard-is-emptied",
            "a-real-trigger-after-evidence-gives-no-life-when-its-target-is-gone",
            "a-real-trigger-collects-exactly-its-evidence-and-not-a-second-time",
            "a-real-trigger-collects-more-than-its-evidence-with-one-card-of-greater-mana-value",
            "a-real-trigger-stuns-a-creature-that-is-tapped-already-after-evidence",
            "a-real-ward-that-asks-for-evidence-counters-a-spell-whose-caster-keeps-the-cards",
            "a-real-ward-that-asks-for-evidence-is-paid-from-the-payers-own-graveyard",
        ],
    ),
    (
        M::EvidenceCollectedUnheard,
        &["701.59a", "701.59b"],
        &[
            "a-real-creature-investigates-only-as-its-player-collects-evidence",
            "a-real-creature-makes-one-token-for-each-time-evidence-is-collected",
            "a-real-creature-makes-a-token-as-evidence-is-paid-for-a-spell",
        ],
    ),
    (
        M::ForageUnheard,
        &["701.61a"],
        &[
            "a-real-creature-grows-as-its-controller-forages-for-a-mana-ability",
            "a-real-creature-grows-as-its-controller-forages-for-a-spell",
            "a-real-creature-grows-as-its-controller-forages-for-an-ability",
            "a-real-creature-grows-as-its-controller-forages-with-a-food-for-a-spell",
            "a-real-creature-grows-as-its-controller-forages-with-a-food-for-an-ability",
        ],
    ),
    (
        M::ShownCardUnread,
        &["118.3"],
        &[
            "a-real-instant-gives-life-for-the-mana-value-of-the-shown-card",
            "a-real-instant-takes-the-shown-cards-mana-value-off-a-creature",
            "a-real-instant-with-a-shown-card-of-five-kills-a-creature-of-four-toughness",
            "a-real-sorcery-deals-the-mana-value-of-the-creature-card-its-cost-showed",
            "a-real-sorcery-reads-the-shown-card-after-it-has-left-the-hand",
        ],
    ),
    (
        M::ShownCardLivePowerUnread,
        &["608.2h"],
        &[
            "a-real-reveal-power-sorcery-reads-live-cda-power-and-lki-when-discarded",
        ],
    ),
    (
        M::ShownCardLkiUsesCastPower,
        &["608.2h"],
        &[
            "a-real-reveal-power-sorcery-reads-pre-leave-cda-power-after-discard",
            "two-real-reveal-power-spells-linked-to-one-card-both-read-pre-leave-power",
        ],
    ),
    (
        M::ChosenCreatureKeepsCastPower,
        &["608.2h"],
        &[
            "a-real-blast-and-its-copy-read-the-power-their-creature-last-had",
            "a-real-blast-reads-the-power-its-chosen-creature-last-had",
            "a-real-blast-reads-the-power-of-the-creature-chosen-for-it-as-it-resolves",
        ],
    ),
    (
        M::AnyExiledCardIsWarped,
        &["118.3", "702.185b"],
        &[
            "a-real-blast-is-not-castable-for-another-players-warped-card",
            "a-real-blast-reads-the-power-of-the-warped-card-chosen-in-exile",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EvidenceXAsksOneMore, "gx-core::exec::pay"),
    (
        M::EvidenceOfNoCardUnheard,
        "gx-core::control::activate::costs::evidence",
    ),
    (M::PayTimesUnbounded, "gx-core::exec::pay"),
    (M::ReflexiveNamesNoPlayer, "gx-core::exec::delay"),
    (
        M::EvidenceCountsCards,
        "gx-core::control::activate::costs::evidence",
    ),
    (M::ShownCardUnread, "gx-core::control::cast::costs"),
    (M::ShownCardLivePowerUnread, "gx-core::control::resolve"),
    (M::ShownCardLkiUsesCastPower, "gx-core::act::lki"),
    (M::ChosenCreatureKeepsCastPower, "gx-core::act::lki"),
    (
        M::AnyExiledCardIsWarped,
        "gx-core::control::cast::origin::exile_permit",
    ),
    (
        M::ForageUnheard,
        "gx-core::control::activate::costs::evidence",
    ),
    (
        M::EvidenceCollectedUnheard,
        "gx-core::control::activate::costs::evidence",
    ),
];
