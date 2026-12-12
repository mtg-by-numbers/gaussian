// group: Rules702FlashLife + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::rules_scn_702_flash_life`: the engine
//! point where a flashback cast does not pay the life beside its mana
//! (CR 702.34a, 118.3, 601.2h).

group! {
    Rules702FlashLife;
    /// A spell cast with flashback pays only the mana of its cost, not the
    /// life beside it (wrong, CR 118.3).
    FlashbackLifeNotPaid,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::FlashbackLifeNotPaid, "flashback-life-not-paid")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FlashbackLifeNotPaid,
    &["702.34a"],
    &["a-flashback-with-life-pays-the-life-and-is-exiled"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::FlashbackLifeNotPaid, "gx-core::control::cast::costs")];
