// group: EngUnpaid + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_unpaid`: the engine points for a creature whose
//! attack or block is still being paid for (CR 508.1k, 509.1g; #7121). Compiled in a debug
//! build only.

group! {
    EngUnpaid;
    /// A chosen creature is attacking or blocking before the cost is paid (wrong, CR 508.1k,
    /// 509.1g).
    DeclaredCountsBeforeTheCostIsPaid,
    /// The offer of one more attack or block counts those chosen before as attacking or blocking
    /// while the cost is paid (wrong, CR 508.1k, 509.1g).
    ChosenCountInTheNextOffer,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DeclaredCountsBeforeTheCostIsPaid, "declared-counts-before-the-cost-is-paid"),
    (M::ChosenCountInTheNextOffer, "chosen-count-in-the-next-offer"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SECOND: &[&str] = &[
    "a-second-attack-is-not-offered-when-only-a-bonus-for-attackers-would-pay-for-it",
    "a-second-attack-is-offered-when-the-first-attacker-still-has-its-bonus-for-not-attacking",
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DeclaredCountsBeforeTheCostIsPaid,
        &["508.1k"],
        &[
            "a-bonus-for-attackers-comes-only-once-the-attack-cost-is-paid",
            "a-bonus-of-its-own-while-attacking-comes-only-once-the-attack-cost-is-paid",
            "a-creature-keeps-its-bonus-for-not-attacking-until-its-attack-cost-is-paid",
            "a-penalty-for-attackers-comes-only-once-the-attack-cost-is-paid",
            "an-attacker-nobody-asks-mana-for-is-not-attacking-while-another-attack-is-paid-for",
            "an-attacker-whose-declaration-is-taken-back-has-no-bonus-and-gets-it-once-paid",
            "automatic-payment-uses-the-bonus-an-attacker-has-until-its-cost-is-paid",
            "mana-for-the-greatest-power-is-made-before-the-attacker-gets-its-bonus",
        ],
    ),

    (M::ChosenCountInTheNextOffer, &["508.1k"], SECOND),
    (
        M::DeclaredCountsBeforeTheCostIsPaid,
        &["509.1g"],
        &["a-creature-keeps-its-bonus-for-not-blocking-until-its-block-cost-is-paid"],
    ),
    (
        M::ChosenCountInTheNextOffer,
        &["509.1g"],
        &["more-blocks-are-offered-when-the-first-blocker-still-has-its-bonus-for-not-blocking"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DeclaredCountsBeforeTheCostIsPaid, "gx-state::event::emit::unpaid"),
    (M::ChosenCountInTheNextOffer, "gx-core::control::combat::afford"),
];
