// group: EngStanding + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_standing`: engine points for an intervening "if" about the
//! controller against each opponent (CR 603.4, 119.1, 402.3) and about its party or devotion
//! (CR 700.8a, 700.5). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, compiled in a debug build only.

group! {
    EngStanding;
    /// "More than each opponent" holds when one is tied (wrong, CR 603.4).
    TieIsMore,
    /// "Than each opponent" holds when it is true of one of them (wrong, CR 603.4).
    OneOpponentIsEnough,
    /// The size of the party or the devotion is not asked for (wrong, CR 603.4).
    OwnTotalIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TieIsMore, "standing-tie-is-more"),
    (M::OneOpponentIsEnough, "standing-one-opponent-is-enough"),
    (M::OwnTotalIgnored, "own-total-condition-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TieIsMore,
        &["603.4"],
        &["a-real-more-cards-in-hand-than-each-opponent-is-false-with-one-tied"],
    ),
    (
        M::OneOpponentIsEnough,
        &["603.4"],
        &[
            "a-real-more-cards-in-hand-than-each-opponent-is-false-with-one-tied",
            "a-real-attacker-whose-controller-is-second-in-life-draws-nothing",
        ],
    ),
    (
        M::OwnTotalIgnored,
        &["700.8a", "700.5"],
        &[
            "a-real-full-party-is-the-controllers-own",
            "a-real-devotion-does-not-count-an-opponents-permanents",
            "a-real-equipment-prevents-damage-only-while-its-controller-has-a-full-party",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TieIsMore, "gx-core::trigger::cond::compare"),
    (M::OneOpponentIsEnough, "gx-core::trigger::cond::compare"),
    (M::OwnTotalIgnored, "gx-core::trigger::cond"),
];
