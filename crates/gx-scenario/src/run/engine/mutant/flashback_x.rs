// group: FlashbackX + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::flashback_x`: wrong engines for a spell cast from a graveyard: the X
//! of one cast from there or from exile for a cost without `{X}` (CR 107.3b, 118.9), and what retrace and
//! jump-start ask for beside the card's own cost (CR 118.8, 702.81a, 702.133a). The engine points are
//! cold `gx_state::mutant::on` points in `gx-core`. Debug builds only.

group! {
    FlashbackX;
    /// X is announced, and paid, for a cost without `{X}` (wrong, CR 107.3b).
    YardCostAnnouncesX,
    /// Retrace and jump-start let the card be cast as its printed face alone (wrong, CR 709.3).
    GivenWayPrintedFace,
    /// A cast with two parts that are no mana pays its own and not the way's (wrong, CR 118.8).
    WayAsksForOnePart,
    /// Of two parts, the discard that any card pays comes first (wrong, CR 601.2h).
    WideDiscardFirst,
    /// One card in hand is enough for two parts that discard (wrong, CR 118.3).
    OneCardPaysTwoDiscards,
    /// A card with morph that has retrace is cast face up alone (wrong, CR 702.37c).
    RetraceFaceDownUnoffered,
    /// What gives a card a way to be cast is asked about its own face, for a cast face down (wrong, CR 601.3e).
    GivenWayReadsTheFace,
    /// The discard that any card pays comes before the exile of a card of the hand (wrong, CR 601.2h).
    WideDiscardBeforeExile,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::YardCostAnnouncesX, "yard-cost-announces-x"),
    (M::GivenWayPrintedFace, "given-way-lists-the-printed-face"),
    (M::WayAsksForOnePart, "way-to-cast-asks-for-one-part"),
    (M::WideDiscardFirst, "wide-discard-paid-first"),
    (M::OneCardPaysTwoDiscards, "one-card-pays-two-discards"),
    (M::RetraceFaceDownUnoffered, "retrace-face-down-unoffered"),
    (M::GivenWayReadsTheFace, "given-way-reads-the-face-under-it"),
    (M::WideDiscardBeforeExile, "wide-discard-before-exile"),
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
        M::WideDiscardFirst,
        &["702.81a"],
        &["a-spell-with-given-retrace-discards-for-its-own-cost-too"],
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
        M::WideDiscardBeforeExile,
        &["702.133a"],
        &["a-card-exiled-for-an-alternative-cost-is-chosen-before-the-one-jump-start-discards"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::YardCostAnnouncesX, "gx-core::control::cast::origin"),
    (M::GivenWayPrintedFace, "gx-core::control::cast::origin"),
    (M::WayAsksForOnePart, "gx-core::control::cast::costs"),
    (M::WideDiscardFirst, "gx-core::control::cast::costs"),
    (M::OneCardPaysTwoDiscards, "gx-core::control::cast::origin"),
    (M::RetraceFaceDownUnoffered, "gx-core::control::cast::origin"),
    (M::GivenWayReadsTheFace, "gx-core::control::cast::origin"),
    (M::WideDiscardBeforeExile, "gx-core::control::cast::costs"),
];
