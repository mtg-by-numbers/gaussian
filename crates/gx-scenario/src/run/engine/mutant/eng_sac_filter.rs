// group: EngSacFilter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_sac_filter`: the engine point for a
//! sacrifice leg of the mana potential beside a coupled ability that taps the
//! permanent it sacrifices (CR 118.3, 601.2g, 601.2h, 605.3a; #6401). A variant
//! is a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngSacFilter;
    /// The mana a leg makes by sacrificing a permanent pays the cost of that
    /// permanent's own `{1}, {T}` filter, so a cast only that pays is listed
    /// (wrong, CR 601.2g, 601.2h, 118.3).
    SacLegFeedsTapFilter,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SacLegFeedsTapFilter, "sac-leg-feeds-tap-filter")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SacLegFeedsTapFilter,
    &["605.3a", "118.3"],
    &["a-sacrificed-artifact-does-not-pay-its-own-tap-filter"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::SacLegFeedsTapFilter,
    "gx-core::control::activate::potential::coupled",
)];
