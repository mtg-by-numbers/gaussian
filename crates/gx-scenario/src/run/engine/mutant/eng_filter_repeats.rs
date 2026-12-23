// group: EngFilterRepeats + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_filter_repeats`: the engine point for
//! automatic payment through a mana ability with neither `{T}` nor a limit (CR
//! 601.2g, 605.3a; 05 "A source that costs mana, last", #6666). Compiled in a
//! debug build only.

group! {
    EngFilterRepeats;
    /// Automatic payment uses such an ability only where the pool then covers more
    /// of the total at once, so a unit it has to turn later is never turned and
    /// the cast is not paid (wrong, CR 601.2g, 605.3a).
    FilterUsesLeftNotCompared,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::FilterUsesLeftNotCompared,
    "filter-uses-left-not-compared",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FilterUsesLeftNotCompared,
    &["605.3a"],
    &["the-payer-turns-mana-only-into-what-the-total-lacks"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::FilterUsesLeftNotCompared,
    "gx-core::control::activate::filter",
)];
