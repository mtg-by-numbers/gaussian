// group: EngSacFedFilter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_sac_fed_filter`: the engine point for
//! a mana ability without `{T}` whose mana cost is paid in its own window by a
//! mana ability that sacrifices its source (CR 605.3a, 113.7a; #6401). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngSacFedFilter;
    /// A payment window never lists a mana ability whose mana cost the pool
    /// does not pay, so the only order that pays a cast (the ability first,
    /// its cost from sacrificing its own source) is never offered (wrong, CR
    /// 605.3a, 113.7a).
    SacFedFilterUnlisted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SacFedFilterUnlisted, "sac-fed-filter-unlisted")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SacFedFilterUnlisted,
    &["605.3a"],
    &["a-filter-paid-by-sacrificing-its-own-source-still-adds-its-mana"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::SacFedFilterUnlisted,
    "gx-core::control::activate::afford::fed",
)];
