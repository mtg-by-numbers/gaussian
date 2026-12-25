// group: EngPaidManaAbility + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_paid_mana_ability`: the engine point
//! for a mana ability that costs mana, activated with priority (CR 605.3a,
//! 602.2b, 601.2g; #6782). A variant is a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngPaidManaAbility;
    /// With priority, a mana ability that costs mana is listed only when the
    /// pool pays it already, not when another source could (wrong, CR 605.3a,
    /// 601.2g).
    PaidManaAbilityReadsPoolOnly,
    /// Such an ability begins with no undo mark: when its payment is given up,
    /// what was tapped for it stays tapped and its mana stays in the pool
    /// (wrong, CR 734.1).
    PaidManaAbilityUnmarked,
    /// The judge counts such an ability that gives its source up for its own payment, and the card
    /// it puts into the graveyard (wrong, CR 605.3a, 601.2h).
    CountedForItself,
    /// Such an ability that takes life too is listed for a source that takes that life first
    /// (wrong, CR 118.3, 119.4).
    SourceLifeUnread,
    /// It is listed only when plain sources, `{T}` and nothing else, pay for it (wrong, CR 605.3a,
    /// 601.2g).
    PlainSourcesAlonePay,
    /// It is listed also where the payment judge does not know whether it can be paid (wrong,
    /// CR 605.3a, 601.2h).
    InDoubtItIsListed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PaidManaAbilityReadsPoolOnly,
        "paid-mana-ability-reads-pool-only",
    ),
    (M::PaidManaAbilityUnmarked, "paid-mana-ability-unmarked"),
    (M::CountedForItself, "paid-mana-ability-counted-for-itself"),
    (M::SourceLifeUnread, "paid-mana-ability-source-life-unread"),
    (M::PlainSourcesAlonePay, "paid-mana-ability-judge-unasked"),
    (M::InDoubtItIsListed, "paid-mana-ability-in-doubt-listed"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PaidManaAbilityReadsPoolOnly,
        &["605.3a"],
        &["a-real-paid-mana-ability-is-paid-by-another-source-with-an-empty-pool"],
    ),
    (
        M::PaidManaAbilityUnmarked,
        &["605.3a"],
        &["a-paid-mana-ability-given-up-takes-its-payment-back"],
    ),
    (
        M::CountedForItself,
        &["605.3a"],
        &["a-paid-mana-ability-that-sacrifices-its-source-puts-no-card-into-the-graveyard-for-its-own-payment"],
    ),
    (
        M::SourceLifeUnread,
        &["118.3"],
        &["a-paid-mana-ability-is-not-offered-when-its-only-source-takes-the-life-it-costs"],
    ),
    (
        M::PlainSourcesAlonePay,
        &["605.3a"],
        &["a-paid-mana-ability-is-paid-by-a-creature-given-up-for-mana"],
    ),
    (
        M::InDoubtItIsListed,
        &["118.3"],
        &["a-paid-mana-ability-no-one-can-be-sure-of-waits-for-its-mana"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PaidManaAbilityReadsPoolOnly,
        "gx-core::control::activate::afford::fed",
    ),
    (
        M::PaidManaAbilityUnmarked,
        "gx-core::control::activate::afford::fed",
    ),
    (M::CountedForItself, "gx-core::control::activate::question"),
    (M::SourceLifeUnread, "gx-core::control::activate::afford::quick"),
    (M::PlainSourcesAlonePay, "gx-core::control::question::listed"),
    (M::InDoubtItIsListed, "gx-core::control::question::listed"),
];
