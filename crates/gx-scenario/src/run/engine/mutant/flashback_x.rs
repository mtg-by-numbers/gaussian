// group: FlashbackX + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::flashback_x`: wrong engines for a spell cast from a graveyard and for
//! a cost paid in place of the mana cost: its X and its hybrid symbols (CR 107.3a, 107.3b, 107.4e, 118.9), what
//! retrace and jump-start ask for beside the card's own cost (CR 118.8, 702.81a, 702.133a), and escape, harmonize
//! and mayhem that a card was given (CR 702.138a, 702.180a, 702.187b). The points are
//! cold `gx_state::mutant::on` points in `gx-core`. Debug builds only.

group! {
    FlashbackX;
    /// X is announced, and paid, for a cost without `{X}` (wrong, CR 107.3b).
    YardCostAnnouncesX,
    /// Retrace and jump-start let the card be cast as its printed face alone (wrong, CR 709.3).
    GivenWayPrintedFace,
    /// A cast with two parts that are no mana pays its own and not the way's (wrong, CR 118.8).
    WayAsksForOnePart,
    /// What is chosen for one part of a cost can be the only thing that pays the next (wrong, CR 601.2h, 118.3).
    PickTakesWhatTheNextPartNeeds,
    /// One card in hand is enough for two parts that discard (wrong, CR 118.3).
    OneCardPaysTwoDiscards,
    /// A card with morph that has retrace is cast face up alone (wrong, CR 702.37c).
    RetraceFaceDownUnoffered,
    /// What gives a card a way to be cast is asked about its own face, for a cast face down (wrong, CR 601.3e).
    GivenWayReadsTheFace,
    /// The `{X}` of a flashback cost is not announced: it is 0 (wrong, CR 107.3a).
    YardCostXUnread,
    /// The hybrid symbols of a cost paid in place of the mana cost cost nothing (wrong, CR 107.4e, 118.9).
    OtherCostSymbolsUnread,
    /// Which cost a spell is cast for is asked before its hybrid symbols are looked at (wrong, CR 601.2b).
    SymbolsToComeUnread,
    /// A spell cast with an escape its card was given exiles nothing (wrong, CR 702.138a).
    GivenEscapeExilesNone,
    /// The cards for escape are exiled before the spell's own cost is paid (wrong, CR 601.2h).
    GivenEscapeExilesFirst,
    /// What the spell's own cost puts into the graveyard or takes from there is not counted (wrong, CR 118.3).
    EscapeCountsNoCostBeside,
    /// A card given up for the spell's own cost counts for escape though something exiles it (wrong, CR 614.6).
    EscapeCountsCardsSentElsewhere,
    /// The creature tapped for harmonize is not counted as a kicker or buyback is announced (wrong, CR 702.180a).
    HarmonizeKickerIgnoresTap,
    /// A creature that escaped with an escape it was given did not escape (wrong, CR 702.138b).
    GivenEscapeNotMarked,
    /// A card given mayhem is cast though it was not discarded this turn (wrong, CR 702.187b).
    GivenMayhemOfAnyCard,
    /// A spell cast for the cost of a given ability may pay another alternative cost (wrong, CR 118.9a).
    GivenCostAndAnother,
    /// The frame does not keep the written flashback cost a card was given: the mana cost is paid (wrong, CR 118.9).
    GivenWrittenCostUnkept,
    /// A written flashback a card was given is offered at the card's mana cost too (wrong, CR 702.34a).
    GivenWrittenCostAtManaCost,
    /// Nothing says that a spell was cast for the keyword cost a rule gave (wrong, CR 702.185a).
    GivenKeywordCostNotMarked,
    /// Only a rider the card prints acts, so a given warp never exiles (wrong, CR 702.185a).
    GivenWarpRiderUnread,
    /// A cost with a time of its own is paid at any time (wrong, CR 702.190a).
    KeywordCostAnyTime,
    /// A permission to cast for one keyword's cost leaves the card its other costs (wrong, CR 118.9b, 702.190a).
    PermitKeywordUnread,
    /// A land with mayhem is played though it was not discarded this turn (wrong, CR 702.187c).
    MayhemLandOfAnyCard,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::YardCostAnnouncesX, "yard-cost-announces-x"),
    (M::GivenWayPrintedFace, "given-way-lists-the-printed-face"),
    (M::WayAsksForOnePart, "way-to-cast-asks-for-one-part"),
    (M::PickTakesWhatTheNextPartNeeds, "pick-takes-what-the-next-part-needs"),
    (M::OneCardPaysTwoDiscards, "one-card-pays-two-discards"),
    (M::RetraceFaceDownUnoffered, "retrace-face-down-unoffered"),
    (M::GivenWayReadsTheFace, "given-way-reads-the-face-under-it"),
    (M::YardCostXUnread, "yard-cost-x-unread"),
    (M::OtherCostSymbolsUnread, "other-cost-symbols-unread"),
    (M::SymbolsToComeUnread, "symbols-to-come-unread"),
    (M::GivenEscapeExilesNone, "given-escape-exiles-none"),
    (M::GivenEscapeExilesFirst, "given-escape-exiles-first"),
    (M::EscapeCountsNoCostBeside, "escape-counts-no-cost-beside"),
    (M::EscapeCountsCardsSentElsewhere, "escape-counts-cards-sent-elsewhere"),
    (M::HarmonizeKickerIgnoresTap, "harmonize-kicker-ignores-tap"),
    (M::GivenEscapeNotMarked, "given-escape-not-marked"),
    (M::GivenMayhemOfAnyCard, "given-mayhem-of-any-card"),
    (M::GivenCostAndAnother, "given-cost-and-another"),
    (M::GivenWrittenCostUnkept, "given-flashback-written-cost-unkept"),
    (M::GivenWrittenCostAtManaCost, "given-flashback-written-cost-at-mana-cost"),
    (M::GivenKeywordCostNotMarked, "given-keyword-cost-not-marked"),
    (M::GivenWarpRiderUnread, "given-warp-rider-unread"),
    (M::KeywordCostAnyTime, "keyword-cost-any-time"),
    (M::PermitKeywordUnread, "permit-keyword-unread"),
    (M::MayhemLandOfAnyCard, "mayhem-land-of-any-card"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::YardCostAnnouncesX,
        &["107.3b"],
        &["a-real-flashback-cost-without-x-asks-for-no-x"],
    ),
    (
        M::YardCostAnnouncesX,
        &["601.3a"],
        &["a-real-ban-on-cheap-spells-covers-a-flashback-cast-whose-x-is-0"],
    ),
    (
        M::GivenWayPrintedFace,
        &["702.81a", "702.133a"],
        &[
            "a-card-given-retrace-is-cast-as-each-of-its-faces",
            "a-split-card-given-jump-start-is-cast-as-either-half",
            "a-real-emblem-gives-instant-and-sorcery-cards-retrace",
        ],
    ),
    (
        M::WayAsksForOnePart,
        &["702.81a", "702.133a"],
        &[
            "a-spell-with-given-retrace-is-sacrificed-for-and-discarded-for",
            "a-spell-with-given-retrace-discards-for-its-own-cost-too",
            "a-sorcery-given-jump-start-waits-for-a-main-phase-and-discards-for-both-costs",
        ],
    ),
    (
        M::PickTakesWhatTheNextPartNeeds,
        &["118.3"],
        &["the-one-green-land-is-left-for-the-land-that-a-real-spell-cast-again-discards"],
    ),
    (
        M::RetraceFaceDownUnoffered,
        &["702.37c"],
        &["a-morph-card-given-retrace-is-cast-face-down-for-three-and-a-land"],
    ),
    (
        M::OneCardPaysTwoDiscards,
        &["702.81a"],
        &["a-spell-with-given-retrace-discards-for-its-own-cost-too"],
    ),
    (
        M::OneCardPaysTwoDiscards,
        &["118.3"],
        &[
            "one-card-is-not-discarded-for-an-alternative-cost-and-for-retrace-too",
            "one-card-is-not-exiled-for-an-alternative-cost-and-discarded-for-jump-start-too",
        ],
    ),
    (
        M::OneCardPaysTwoDiscards,
        &["702.27a"],
        &["a-buyback-that-discards-two-cards-leaves-one-for-retrace"],
    ),
    (
        M::GivenWayReadsTheFace,
        &["601.3e"],
        &[
            "a-morph-card-given-retrace-for-its-creature-type-has-none-face-down",
            "a-land-card-with-morph-has-retrace-face-down-where-nonland-cards-are-given-it",
        ],
    ),
    (
        M::YardCostXUnread,
        &["107.3a"],
        &[
            "a-real-flashback-cost-with-x-of-three-mills-twice-as-many",
            "a-real-flashback-cost-with-x-of-two-and-three-red-symbols-deals-x-damage",
            "a-real-harmonize-cost-with-x-of-two-paid-with-mana-exiles-x-cards",
        ],
    ),
    (
        M::OtherCostSymbolsUnread,
        &["107.4e"],
        &[
            "a-real-creature-is-not-castable-with-one-mana-of-its-colours-52867cdd",
            "a-real-creature-with-no-mana-cost-is-not-cast-for-a-hybrid-symbol-with-another-colour",
            "a-real-mayhem-cost-with-a-hybrid-symbol-is-not-paid-with-other-mana-4ec8a5ea",
            "a-real-sneak-cost-with-a-hybrid-symbol-is-not-paid-with-three-mana",
            "a-real-warp-cost-of-a-hybrid-symbol-is-not-paid-with-another-colour",
        ],
    ),
    (
        M::SymbolsToComeUnread,
        &["107.4e"],
        &[
            "a-real-creature-whose-hybrid-symbols-leave-its-mana-cost-short-is-evoked-52867cdd",
            "a-real-creature-whose-hybrid-symbols-leave-its-mana-cost-short-is-evoked-e5e8fce4",
        ],
    ),
    (M::GivenEscapeExilesNone, &["702.138a"], &["a-spell-with-given-escape-has-no-other-alternative-cost", "a-real-land-gives-dinosaur-cards-escape"]),
    (M::GivenEscapeExilesFirst, &["601.2h"], &["a-spell-with-given-escape-sacrifices-first-and-exiles-that-card"]),
    (M::EscapeCountsNoCostBeside, &["118.3"], &["a-spell-with-given-escape-and-its-own-exile-needs-four-other-cards"]),
    (M::EscapeCountsCardsSentElsewhere, &["614.6"], &["a-creature-that-one-real-enchantment-exiles-does-not-pay-for-given-escape", "a-creature-that-another-real-enchantment-exiles-does-not-pay-for-given-escape"]),
    (M::HarmonizeKickerIgnoresTap, &["702.180a"], &["a-creature-tapped-for-given-harmonize-pays-for-the-kicker", "a-creature-tapped-for-given-harmonize-pays-for-the-buyback"]),
    (M::GivenEscapeNotMarked, &["702.138b"], &["a-real-creature-that-prints-escape-has-escaped-with-the-one-it-was-given-too"]),
    (M::GivenMayhemOfAnyCard, &["702.187b"], &["a-real-creature-gives-nonland-cards-mayhem-the-turn-they-are-discarded"]),
    (M::GivenCostAndAnother, &["702.138a"], &["a-spell-with-given-escape-has-no-other-alternative-cost"]),
    (M::KeywordCostAnyTime, &["702.190a"], &["a-real-class-gives-graveyard-creatures-sneak"]),
    (M::PermitKeywordUnread, &["702.190a"], &["a-real-class-permission-casts-a-flash-creature-for-its-sneak-cost-alone"]),
    (M::MayhemLandOfAnyCard, &["702.187c"], &["a-real-land-with-mayhem-is-played-from-the-graveyard-the-turn-it-is-discarded"]),
    (M::GivenKeywordCostNotMarked, &["702.185a"], &["a-real-given-warp-is-one-choice-beside-the-mana-cost-and-a-countered-spell-is-not-exiled-later"]),
    (M::GivenWarpRiderUnread, &["702.185a"], &["a-real-pilot-gives-artifact-and-red-creature-cards-in-hand-warp"]),
    (M::GivenWrittenCostUnkept, &["118.9"], &["a-real-lotus-gives-instant-and-sorcery-cards-flashback-and-lessons-one-for-one"]),
    (M::GivenWrittenCostAtManaCost, &["702.34a"], &["a-real-lotus-gives-instant-and-sorcery-cards-flashback-and-lessons-one-for-one"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::YardCostAnnouncesX, "gx-core::control::cast::origin"),
    (M::GivenWayPrintedFace, "gx-core::control::cast::origin"),
    (M::WayAsksForOnePart, "gx-core::control::cast::costs"),
    (
        M::PickTakesWhatTheNextPartNeeds,
        "gx-core::control::cast::costs",
    ),
    (M::OneCardPaysTwoDiscards, "gx-core::control::cast::origin"),
    (M::RetraceFaceDownUnoffered, "gx-core::control::cast::origin"),
    (M::GivenWayReadsTheFace, "gx-core::control::cast::origin"),
    (M::YardCostXUnread, "gx-core::control::cast::origin"),
    (M::OtherCostSymbolsUnread, "gx-core::control::cast::flex"),
    (M::SymbolsToComeUnread, "gx-core::control::cast::kick"),
    (M::GivenEscapeExilesNone, "gx-core::control::cast::costs"),
    (M::GivenEscapeExilesFirst, "gx-core::control::cast::costs"),
    (M::EscapeCountsNoCostBeside, "gx-core::control::cast::origin"),
    (M::EscapeCountsCardsSentElsewhere, "gx-core::control::cast::origin"),
    (M::HarmonizeKickerIgnoresTap, "gx-core::control::cast"),
    (M::GivenEscapeNotMarked, "gx-core::control::cast::origin"),
    (M::GivenMayhemOfAnyCard, "gx-core::control::cast::origin"),
    (M::GivenCostAndAnother, "gx-core::control::cast::origin"),
    (M::GivenWrittenCostUnkept, "gx-core::control::cast::origin"),
    (M::GivenWrittenCostAtManaCost, "gx-core::control::cast::origin"),
    (M::GivenKeywordCostNotMarked, "gx-core::control::cast::origin"),
    (M::GivenWarpRiderUnread, "gx-core::control::cast::origin"),
    (M::KeywordCostAnyTime, "gx-core::control::cast::origin"),
    (M::PermitKeywordUnread, "gx-core::control::cast::origin"),
    (M::MayhemLandOfAnyCard, "gx-core::control::land"),
];
