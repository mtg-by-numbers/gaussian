// group: Rules602SacrificeAll + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::rules_scn_602_sacrifice_all`: the wrong
//! engine for a sacrifice of a whole set as a cost (CR 602.2b, 701.21a): only
//! one permanent of the set is sacrificed.

group! {
    Rules602SacrificeAll;
    /// A cost that sacrifices all of a set takes one of it (wrong, CR 602.2b:
    /// the whole cost is paid).
    SacrificeAllTakesOne,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SacrificeAllTakesOne, "sacrifice-all-takes-one")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SacrificeAllTakesOne,
    &["602.2b"],
    &["a-real-cost-that-sacrifices-all-your-lands-takes-every-one-without-a-question"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::SacrificeAllTakesOne, "gx-core::control::activate")];
