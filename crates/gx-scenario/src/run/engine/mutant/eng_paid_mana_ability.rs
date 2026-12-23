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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PaidManaAbilityReadsPoolOnly,
        "paid-mana-ability-reads-pool-only",
    ),
    (M::PaidManaAbilityUnmarked, "paid-mana-ability-unmarked"),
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
];
