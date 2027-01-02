// group: Deck117A + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_117_a`: wrong engines for the cards of deck list 117,
//! first half (#5159). Each variant turns on a cold `gx_state::mutant::on` point in `gx-core`.
//! Compiled in a debug build only.

group! {
    Deck117A;
    /// A permanent put onto the battlefield "tapped" by a look or a search enters untapped
    /// (CR 701.20e, 110.2a).
    PutOntoBattlefieldUntapped,
    /// A Vehicle's crew ability resolving is never heard as "becomes crewed" (CR 702.122e).
    CrewedNotHeard,
    /// A creature that crews "as though its power were 2 greater" counts its own power only
    /// (CR 702.122a, 609.4), and one that saddles so too (CR 702.171a).
    CrewBonusIgnored,
    /// What a creature counts for more as it crews counts as it saddles too, and the other way round
    /// (wrong, CR 702.122a, 702.171a).
    TapBonusForEitherCost,
    /// A creature that crews Vehicles or saddles Mounts for more counts for more whatever has the ability
    /// (wrong, CR 609.4, 702.171a).
    TapRuleForAnyHost,
    /// A creature's rule to untap in each other player's untap step does nothing (CR 502.3).
    UntapOthersStepsIgnored,
    /// That rule untaps every permanent of its controller, whichever ones it names (wrong, CR 502.3).
    UntapOthersOfAnyPermanent,
    /// Only the first rules of a seat with many such permanents are read (wrong, CR 502.3).
    UntapOthersFirstRulesOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PutOntoBattlefieldUntapped,
        "put-onto-battlefield-enters-untapped",
    ),
    (M::CrewedNotHeard, "crewed-not-heard"),
    (M::CrewBonusIgnored, "crew-bonus-ignored"),
    (M::TapBonusForEitherCost, "tap-bonus-for-either-cost"),
    (M::TapRuleForAnyHost, "tap-rule-for-any-host"),
    (M::UntapOthersStepsIgnored, "untap-others-steps-ignored"),
    (M::UntapOthersOfAnyPermanent, "untap-others-any-permanent"),
    (
        M::UntapOthersFirstRulesOnly,
        "untap-others-first-rules-only",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PutOntoBattlefieldUntapped,
        &["401.5"],
        &["a-real-look-at-the-top-puts-a-land-onto-the-battlefield-tapped"],
    ),
    (
        M::CrewedNotHeard,
        &["702.122e"],
        &["a-real-vehicle-becomes-crewed-when-its-crew-ability-resolves"],
    ),
    (
        M::CrewBonusIgnored,
        &["609.4", "702.171a"],
        &[
            "a-real-pilot-token-crews-as-though-its-power-were-two-greater",
            "a-real-pilot-saddles-as-though-its-power-were-two-greater",
            "a-real-token-of-a-land-saddles-a-mount-alone",
            "a-real-pilot-of-power-below-zero-still-adds-its-bonus",
            "two-real-pilots-each-add-their-own-bonus",
        ],
    ),
    (
        M::TapBonusForEitherCost,
        &["702.171a"],
        &["a-real-crewing-bonus-does-not-count-to-saddle"],
    ),
    (
        M::TapRuleForAnyHost,
        &["609.4"],
        &[
            "a-real-mount-that-is-none-any-more-takes-no-bonus",
            "a-real-mount-that-is-none-any-more-is-not-saddled-by-toughness",
        ],
    ),
    (
        M::UntapOthersStepsIgnored,
        &["502.3"],
        &["a-real-creature-untaps-its-controllers-creatures-in-each-other-players-untap-step"],
    ),
    (
        M::UntapOthersOfAnyPermanent,
        &["502.3"],
        &[
            "a-real-creature-untaps-its-controllers-creatures-in-each-other-players-untap-step",
            "a-real-soldier-untaps-only-itself-in-each-other-players-untap-step",
        ],
    ),
    (
        M::UntapOthersFirstRulesOnly,
        &["502.3"],
        &["a-real-crowd-of-soldiers-untaps-each-of-them-in-another-players-untap-step"],
    ),
];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[
    (M::PutOntoBattlefieldUntapped, "gx-core::exec::library"),
    (M::CrewedNotHeard, "gx-core::exec::status"),
    (M::CrewBonusIgnored, "gx-core::control::player_rules"),
    (M::TapBonusForEitherCost, "gx-core::control::player_rules"),
    (M::TapRuleForAnyHost, "gx-core::control::player_rules"),
    (M::UntapOthersStepsIgnored, "gx-core::control::step"),
    (
        M::UntapOthersOfAnyPermanent,
        "gx-core::control::player_rules",
    ),
    (
        M::UntapOthersFirstRulesOnly,
        "gx-core::control::player_rules",
    ),
];
