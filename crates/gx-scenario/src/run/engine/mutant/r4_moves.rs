//! `gx-scenario::run::engine::mutant::r4_moves`: engine points for exert
//! (CR 701.43b, 701.43c, 701.10g). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    R4Moves;
    /// Exerting a permanent that is not tapped does nothing (CR 701.43b).
    ExertUntappedIgnored,
    /// Exerting an already exerted permanent removes the mark instead of
    /// letting both effects expire together (CR 701.43b).
    ExertTwiceCancels,
    /// An object that is not on the battlefield can be exerted (CR 701.43c).
    ExertOffBattlefield,
    /// Doubling the damage a source would deal adds the factor instead of
    /// multiplying by it (CR 701.10g).
    DamageDoubleAdds,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExertUntappedIgnored, "exert-untapped-ignored"),
    (M::ExertTwiceCancels, "exert-twice-cancels"),
    (M::ExertOffBattlefield, "exert-off-battlefield"),
    (M::DamageDoubleAdds, "damage-double-adds-two"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExertUntappedIgnored,
        &["701.43b"],
        &["exerting-an-untapped-permanent-twice-expires-together"],
    ),
    (
        M::ExertTwiceCancels,
        &["701.43b"],
        &["exerting-an-untapped-permanent-twice-expires-together"],
    ),
    (
        M::ExertOffBattlefield,
        &["701.43c"],
        &["an-object-off-the-battlefield-cannot-be-exerted"],
    ),
    (
        M::DamageDoubleAdds,
        &["701.10g"],
        &["doubling-the-damage-a-source-would-deal-replaces-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExertUntappedIgnored, "gx-core::exec::status"),
    (M::ExertTwiceCancels, "gx-core::exec::status"),
    (M::ExertOffBattlefield, "gx-core::exec::status"),
    (M::DamageDoubleAdds, "gx-core::replace::damage_amount"),
];
