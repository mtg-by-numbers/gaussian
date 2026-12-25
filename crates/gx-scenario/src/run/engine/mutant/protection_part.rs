// group: ProtectionPart + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::protection_part`: the engine point for a shield used in part on damage that protection covers
//! (`gx-core::replace::protection`; CR 615.7, 616.1). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ProtectionPart;
    /// The shield takes all it can of the damage protection covers, whatever amount its player chose (wrong, CR 615.7).
    ShieldPartIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ShieldPartIgnored, "protected-shield-part-ignored")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ShieldPartIgnored,
    &["615.7"],
    &["a-shield-is-split-between-damage-protection-covers-and-damage-it-does-not"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ShieldPartIgnored, "gx-core::replace")];
