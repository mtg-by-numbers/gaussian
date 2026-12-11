// group: EngPtCountSubtype + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_pt_count_subtype`: engine point for
//! subtype filtering on counted P/T statics and CDAs that also carry `Extra`
//! predicates such as `COUNT_OTHER_SOURCE` (CR 205.3m, 611.3a, 613.4c).
//! Compiled in a debug build only.

group! {
    EngPtCountSubtype;
    /// A counted P/T part with extra predicates (other, untapped, supertype,
    /// keyword, negated types) drops its subtype filter, counting non-matching
    /// permanents too (CR 205.3m, 611.3a, 613.4c).
    PtCountExtraDropsSubtype,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::PtCountExtraDropsSubtype, "pt-count-extra-drops-subtype")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PtCountExtraDropsSubtype,
    &["613.4c", "611.3a"],
    &["a-counted-pump-with-other-filters-by-subtype"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::PtCountExtraDropsSubtype, "gx-view::chars::scope")];
