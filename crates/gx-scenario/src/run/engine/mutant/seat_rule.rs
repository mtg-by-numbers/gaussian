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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SeatRuleIsItsMakers, "seat-rule-is-its-makers"),
    (M::SeatCostUnread, "seat-cost-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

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
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SeatRuleIsItsMakers, "gx-core::control::player_rules"),
    (M::SeatCostUnread, "gx-core::control::cast::costmods"),
];
