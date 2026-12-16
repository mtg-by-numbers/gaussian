// group: PreventionRemoveMany + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::prevention_remove_many`: the engine point ([`POINTS`]) of a static prevention
//! that removes one +1/+1 counter for each damage prevented (issue 2726; CR 615.5, 122.1).

group! {
    PreventionRemoveMany;
    /// "Remove that many counters" removes one (wrong, CR 615.5).
    RemoveOneNotMany,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::RemoveOneNotMany, "prevention-remove-one-not-many")];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RemoveOneNotMany,
    &["615.5"],
    &["a-real-self-prevention-removes-that-many-counters-and-no-more-than-it-has"],
)];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[(M::RemoveOneNotMany, "gx-core::replace")];
