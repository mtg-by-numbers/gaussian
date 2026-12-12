// group: EngCostFilter + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_cost_filter`: the wrong compile of
//! an affinity whose filter is neither a card type nor a subtype (CR 702.41a,
//! 601.2f). A variant is a one-line wrong branch in `gx-front` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    EngCostFilter;
    /// Affinity for a filter counts the permanents of every controller, not
    /// only the ones its caster controls (wrong, CR 702.41a: "you control").
    AffinityFilterCountsAnyController,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AffinityFilterCountsAnyController,
    &["601.2f"],
    &["a-real-affinity-for-artifact-creatures-counts-both-types-at-once"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::AffinityFilterCountsAnyController,
    "gx-front::lower::mech::arms",
)];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AffinityFilterCountsAnyController => "affinity-filter-counts-any-controller",
    }
}
