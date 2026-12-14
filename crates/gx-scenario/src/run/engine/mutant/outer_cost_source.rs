// group: OuterCostSource + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::outer_cost_source`: the wrong engine of a mana ability
//! paying for another ability's cost (#5311). Turns on a cold `gx_state::mutant::on` point in
//! `gx-core`. Compiled in a debug build only.

group! {
    OuterCostSource;
    /// A mana ability activated while another ability's cost is paid may give up the source that
    /// ability still has to tap or sacrifice, so the cost is left with nothing to pay it with
    /// (CR 118.3, 601.2g broken).
    OuterSourceOffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::OuterSourceOffered, "outer-source-offered")];

/// No engine point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::OuterSourceOffered,
    &["118.3"],
    &["a-real-mana-ability-cannot-sacrifice-the-source-it-pays-for"],
)];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[(M::OuterSourceOffered, "gx-core::control::activate::costs")];
