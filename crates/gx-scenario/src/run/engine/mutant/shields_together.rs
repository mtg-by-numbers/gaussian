// group: ShieldsTogether + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::shields_together`: engine points for several prevention shields that meet damage
//! dealt at once (`gx-core::replace::contest`; CR 615.3, 615.7). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ShieldsTogether;
    /// Each shield is weighed against the later damage as if it were the only one (wrong, CR 615.3, 615.7).
    ShieldWeighedAlone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ShieldWeighedAlone, "shield-weighed-alone")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ShieldWeighedAlone,
    &["615.3"],
    &["two-equal-shields-that-cover-two-attackers-ask-nothing"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ShieldWeighedAlone, "gx-core::replace")];
