// group: SeatRule + HOMES + SCOPED + POINTS
//! Engine points: a static ability about players that an effect gives a player for a time
//! (CR 611.2a), each a one-line wrong branch behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    SeatRule;
    /// The ability is the effect's controller's, not the player's it was given to (CR 109.5).
    SeatRuleIsItsMakers,
    /// What the ability says of the cost of spells is not read (CR 601.2f).
    SeatCostUnread,
    /// A rule for every player is read for the controller of its source alone (CR 109.5).
    WideRuleIsItsControllers,
    /// No rule about spells that can't be countered or legends that are spared is read (CR 101.2, 704.5j).
    ObjectRuleUnread,
    /// "You" in such a rule is the controller of the object asked about (CR 109.5).
    ObjectRuleIsItsObjects,
    /// "Can't play lands" is not read (CR 101.2, 305.2).
    LandPlayBanUnread,
    /// A maximum hand size that is changed is no maximum (CR 402.2).
    ChangedHandSizeIsNone,
    /// A legend that is spared still counts as one of its name (CR 704.5j).
    ExemptLegendStillCounted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SeatRuleIsItsMakers, "seat-rule-is-its-makers"),
    (M::SeatCostUnread, "seat-cost-unread"),
    (M::WideRuleIsItsControllers, "wide-rule-is-its-controllers"),
    (M::ObjectRuleUnread, "object-rule-unread"),
    (M::ObjectRuleIsItsObjects, "object-rule-is-its-objects"),
    (M::LandPlayBanUnread, "land-play-ban-unread"),
    (M::ChangedHandSizeIsNone, "changed-hand-size-is-none"),
    (M::ExemptLegendStillCounted, "exempt-legend-still-counted"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const SPELL: &str =
    "a-real-creature-spell-of-its-controller-cant-be-countered-while-the-rule-lasts";
const ANY_SPELL: &str =
    "a-real-creature-spell-of-any-player-cant-be-countered-but-another-spell-can";
const LEGENDS: &str = "a-real-legend-rule-spares-the-permanents-of-the-player-who-says-so";
const TOKENS: &str =
    "a-real-token-the-legend-rule-passes-over-is-not-counted-with-the-card-it-copies";
const LANDS: &str = "a-real-ban-on-land-plays-wins-over-additional-ones-and-binds-whom-it-names";
const TURN: &str = "a-real-target-player-cant-play-lands-for-the-turn-alone";
const HAND: &str = "a-real-opponents-maximum-hand-size-is-reduced-by-every-such-rule";

/// Claim-scoped engine points: CR ids and the scenario file stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SeatRuleIsItsMakers,
        &["601.3"],
        &[
            "a-real-effect-bars-a-target-player-from-creature-spells-for-the-turn",
            "a-real-attack-bars-the-defending-player-alone",
        ],
    ),
    (
        M::SeatCostUnread,
        &["601.2f"],
        &[
            "a-real-tax-of-an-effect-ends-as-its-controllers-turn-begins",
            "a-real-discount-of-an-effect-adds-up-for-each-attack",
        ],
    ),
    (
        M::WideRuleIsItsControllers,
        &["305.2", "402.2", "601.3e"],
        &[
            "a-real-additional-land-for-each-player-counts-every-source",
            "a-real-hand-size-rule-for-every-player-lasts-while-its-source-does",
            "a-real-flash-rule-for-any-player-ends-as-its-controller-leaves",
        ],
    ),
    (
        M::ObjectRuleUnread,
        &["101.2", "704.5j"],
        &[SPELL, ANY_SPELL, LEGENDS, TOKENS],
    ),
    (M::ObjectRuleIsItsObjects, &["101.2", "704.5j"], &[SPELL, LEGENDS]),
    (M::LandPlayBanUnread, &["101.2", "305.2"], &[LANDS, TURN]),
    (M::ChangedHandSizeIsNone, &["402.2"], &[HAND]),
    (M::ExemptLegendStillCounted, &["704.5j"], &[TOKENS]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SeatRuleIsItsMakers, "gx-core::control::player_rules"),
    (M::SeatCostUnread, "gx-core::control::cast::costmods"),
    (
        M::WideRuleIsItsControllers,
        "gx-core::control::player_rules",
    ),
    (M::ObjectRuleUnread, "gx-core::control::player_rules"),
    (M::ObjectRuleIsItsObjects, "gx-core::control::player_rules"),
    (M::LandPlayBanUnread, "gx-core::control::land"),
    (M::ChangedHandSizeIsNone, "gx-core::control::player_rules"),
    (M::ExemptLegendStillCounted, "gx-core::control::sba"),
];
