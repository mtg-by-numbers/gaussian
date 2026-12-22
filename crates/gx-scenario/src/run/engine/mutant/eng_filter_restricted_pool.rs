// group: EngFilterRestrictedPool + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_filter_restricted_pool`: the engine
//! points for restricted mana in the pool while a mana ability's own cost is
//! paid inside a payment (CR 601.2g, 605.3a, 106.6; #6921). Compiled in a debug
//! build only.

group! {
    EngFilterRestrictedPool;
    /// A restricted unit in the pool makes a mana ability's cost take what the plan
    /// takes, not what the total spares (wrong, CR 601.2g, 605.3a).
    FilterChoiceEndsOnRestrictedMana,
    /// Restricted mana a mana ability's cost admits is no choice for it when the plan
    /// takes mana the total needs (wrong, CR 106.6, 601.2g).
    FilterChoiceSkipsRestrictedMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FilterChoiceEndsOnRestrictedMana, "filter-choice-ends-on-restricted-mana"),
    (M::FilterChoiceSkipsRestrictedMana, "filter-choice-skips-restricted-mana"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FilterChoiceEndsOnRestrictedMana,
        &["601.2g", "605.3a"],
        &["mana-the-rest-needs-stays-when-restricted-mana-is-in-the-pool"],
    ),
    (
        M::FilterChoiceSkipsRestrictedMana,
        &["106.6", "601.2g"],
        &["restricted-mana-pays-an-artifact-s-cost-beside-mana-the-rest-does-not-need"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FilterChoiceEndsOnRestrictedMana, "gx-core::control::activate::filter"),
    (M::FilterChoiceSkipsRestrictedMana, "gx-core::control::activate::filter"),
];
