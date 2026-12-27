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
    /// No permanent is legendary to the legend rule (CR 704.5j).
    LegendRuleUnread,
    /// Two legends with one of two names in common are no group: all their names have to be the
    /// same (wrong, CR 704.5j, 201.2a).
    LegendsNeedEveryName,
    /// +1/+1 and -1/-1 counters stay side by side (CR 704.5q).
    OpposedCountersStay,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DrewEmptySeatSurvives, "drew-empty-seat-survives"),
    (M::PoisonLosesAtEleven, "poison-loses-at-eleven"),
    (M::TokenOutsideStays, "token-outside-battlefield-stays"),
    (M::ZeroToughnessStays, "zero-toughness-stays"),
    (M::LethalDamageUnread, "lethal-damage-unread"),
    (M::DeathtouchMarkUnread, "deathtouch-mark-unread"),
    (M::LegendRuleUnread, "legend-rule-unread"),
    (M::LegendsNeedEveryName, "legends-need-every-name"),
    (M::OpposedCountersStay, "opposed-counters-stay"),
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
    (M::LegendRuleUnread, &["704.5j"], &["legend-rule-keeps-one"]),
    (
        M::LegendsNeedEveryName,
        &["704.5j"],
        &[
            "legends-that-share-one-of-two-names-are-one-group",
            "two-real-legendary-rooms-that-share-one-name-are-one-group",
        ],
    ),
    (M::OpposedCountersStay, &["704.5q"], &["counters-annihilate"]),
];
