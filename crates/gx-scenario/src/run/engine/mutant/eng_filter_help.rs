// group: EngFilterHelp + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_filter_help`: the engine point for what
//! a mana ability's own cost takes from the pool while convoke or delve pays a part
//! of the spell (CR 601.2g, 605.3a, 702.51a, 702.66a; #6953). Compiled in a debug
//! build only.

group! {
    EngFilterHelp;
    /// What convoke or delve can still pay is not counted, so the ability's cost
    /// takes the mana the rest of the spell needs (wrong, CR 601.2g, 702.66a).
    FilterChoiceForgetsHelp,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::FilterChoiceForgetsHelp,
    "filter-choice-forgets-help",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FilterChoiceForgetsHelp,
    &["601.2g", "702.66a"],
    &["an-ability-s-own-cost-leaves-the-mana-delve-does-not-pay"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::FilterChoiceForgetsHelp,
    "gx-core::control::activate::filter",
)];
