//! `gx-scenario::run::engine::mutant::eng_paid_mv`: the engine point for
//! `SACRIFICE_OTHER_MANA_VALUE` recording the sacrificed permanent's mana
//! value as X (CR 400.7j). Compiled in a debug build only.

group! {
    EngPaidMv;
    /// `SACRIFICE_OTHER_MANA_VALUE` records power instead of mana value
    /// (CR 400.7j).
    SacrificeOtherMvRecordsPower,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::SacrificeOtherMvRecordsPower,
    "sacrifice-other-mv-records-power",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SacrificeOtherMvRecordsPower,
    &["400.7j"],
    &["x-is-another-sacrificed-artifacts-mana-value"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::SacrificeOtherMvRecordsPower,
    "gx-core::control::activate::costs::power_x",
)];
