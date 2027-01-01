// group: Cr704SbaPoints + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_704_sba_points`: engine points for the
//! state-based action rules of CR 704.5 that a store-rewriting wrong engine used to
//! prove (#6230). Each variant turns on one `gx_state::mutant` point, a one-line
//! wrong branch in `gx-view`'s `sba_cand`. Compiled in a debug build only.

group! {
    Cr704SbaPoints;
    /// A seat that drew from an empty library does not lose (CR 704.5b).
    DrewEmptySeatSurvives,
    /// A player loses at eleven poison counters, not ten (CR 704.5c).
    PoisonLosesAtEleven,
    /// A token outside the battlefield stays where it is (CR 704.5d).
    TokenOutsideStays,
    /// A creature of toughness 0 stays on the battlefield (CR 704.5f).
    ZeroToughnessStays,
    /// Lethal damage destroys nothing (CR 704.5g).
    LethalDamageUnread,
    /// A deathtouch mark destroys nothing (CR 704.5h).
    DeathtouchMarkUnread,
    /// A planeswalker with loyalty 0 stays on the battlefield (CR 704.5i).
    ZeroLoyaltyStays,
    /// No permanent is legendary to the legend rule (CR 704.5j).
    LegendRuleUnread,
    /// Two legends with one of two names in common are no group: all their names have to be the
    /// same (wrong, CR 704.5j, 201.2a).
    LegendsNeedEveryName,
    /// A legend with two names that lost one choice stays when it is kept in the other (wrong,
    /// CR 704.5j, 704.3).
    LegendKeptAfterItLost,
    /// The choices over legends with two names stand when a player leaves with one of the legends
    /// (wrong, CR 704.5j, 800.4a).
    LegendChoicesOutlastADeparture,
    /// A legend that waits for a choice goes though the rule stopped applying to it when a player
    /// left (wrong, CR 704.5j, 800.4a).
    LegendPendsThoughSpared,
    /// +1/+1 and -1/-1 counters stay side by side (CR 704.5q).
    OpposedCountersStay,
    /// A legend that came back after a departure is not offered at the open choice (wrong, CR 704.5j, 800.4a).
    LegendReturnedNotOffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DrewEmptySeatSurvives, "drew-empty-seat-survives"),
    (M::PoisonLosesAtEleven, "poison-loses-at-eleven"),
    (M::TokenOutsideStays, "token-outside-battlefield-stays"),
    (M::ZeroToughnessStays, "zero-toughness-stays"),
    (M::LethalDamageUnread, "lethal-damage-unread"),
    (M::DeathtouchMarkUnread, "deathtouch-mark-unread"),
    (M::ZeroLoyaltyStays, "zero-loyalty-stays"),
    (M::LegendRuleUnread, "legend-rule-unread"),
    (M::LegendsNeedEveryName, "legends-need-every-name"),
    (M::LegendKeptAfterItLost, "legend-kept-after-it-lost"),
    (
        M::LegendChoicesOutlastADeparture,
        "legend-choices-outlast-a-departure",
    ),
    (M::LegendPendsThoughSpared, "legend-pends-though-spared"),
    (M::OpposedCountersStay, "opposed-counters-stay"),
    (M::LegendReturnedNotOffered, "legend-returned-not-offered"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DrewEmptySeatSurvives,
        &["704.5b"],
        &["drew-from-an-empty-library-loses"],
    ),
    // The same mistake is CR 104.3c's: the loss a short draw brings.
    (
        M::DrewEmptySeatSurvives,
        &["104.3c"],
        &["drawing-more-than-the-library-loses"],
    ),
    (M::PoisonLosesAtEleven, &["704.5c"], &["ten-poison-counters-lose"]),
    (
        M::TokenOutsideStays,
        &["704.5d"],
        &["token-outside-battlefield-ceases"],
    ),
    (M::ZeroToughnessStays, &["704.5f"], &["zero-toughness-dies"]),
    (M::LethalDamageUnread, &["704.5g"], &["lethal-damage-destroys"]),
    (
        M::LethalDamageUnread,
        &["701.8b"],
        &["lethal-damage-destroys-a-creature"],
    ),
    (
        M::DeathtouchMarkUnread,
        &["704.5h"],
        &["deathtouch-damage-destroys"],
    ),
    // The printed-twice scenario: an unread mark is deathtouch failing to
    // destroy, the keyword's own mistake (CR 702.2).
    (
        M::DeathtouchMarkUnread,
        &["702.2"],
        &["deathtouch-twice-destroys-the-blocker"],
    ),
    (
        M::ZeroLoyaltyStays,
        &["704.5i"],
        &[
            "zero-loyalty-planeswalker",
            "a-real-planeswalker-with-no-loyalty-goes-to-the-graveyard",
        ],
    ),
    (M::LegendRuleUnread, &["704.5j"], &["legend-rule-keeps-one"]),
    (
        M::LegendsNeedEveryName,
        &["704.5j"],
        &[
            "legends-that-share-one-of-two-names-are-one-group",
            "two-real-legendary-rooms-that-share-one-name-are-one-group",
        ],
    ),
    (
        M::LegendKeptAfterItLost,
        &["704.5j"],
        &[
            "a-legend-with-two-names-first-is-kept-by-one-choice-and-goes-by-the-other",
            "a-legend-with-two-names-second-is-kept-by-one-choice-and-goes-by-the-other",
            "a-legend-with-two-names-last-is-kept-by-one-choice-and-goes-by-the-other",
        ],
    ),
    (
        M::LegendChoicesOutlastADeparture,
        &["704.5j"],
        &[
            "a-legend-that-lost-leaves-with-its-owner-and-the-other-choice-is-still-made",
            "a-legend-that-was-kept-leaves-with-its-owner-and-the-choice-is-made-again",
        ],
    ),
    (
        M::LegendPendsThoughSpared,
        &["704.5j"],
        &["a-real-legend-rule-stops-applying-when-the-player-who-took-its-ban-leaves"],
    ),
    (M::OpposedCountersStay, &["704.5q"], &["counters-annihilate"]),
    (
        M::LegendReturnedNotOffered,
        &["704.5j"],
        &["a-legend-that-comes-back-is-offered-at-the-open-choice"],
    ),
];
