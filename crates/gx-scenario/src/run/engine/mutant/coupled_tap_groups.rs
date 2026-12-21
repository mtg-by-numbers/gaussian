// group: CoupledTapGroups + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::coupled_tap_groups`: wrong engines of a
//! source with several mana abilities that cost mana and `{T}` (CR 605.3a,
//! 601.2g; `gx_core::control::activate::potential::coupled::tie`, #6409).

group! {
    CoupledTapGroups;
    /// Only a source's first `{T}` ability that costs mana is counted, so a
    /// cast only another of them pays is not listed (wrong, CR 605.3a, 601.2g).
    CoupledTapGroupsFirstOnly,
    /// A source's `{T}` abilities that cost mana are counted as if each had a
    /// `{T}` of its own, so one source makes the mana of two and an unpayable
    /// cast is listed (wrong, CR 605.3a).
    CoupledTapGroupsUntied,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CoupledTapGroupsFirstOnly, "coupled-tap-groups-first-only"),
    (M::CoupledTapGroupsUntied, "coupled-tap-groups-untied"),
];

pub const ALL: &[(M, &[&str])] = &[];

const FORD: &str = "a-real-land-of-two-paid-tap-abilities-makes-the-mana-of-either";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CoupledTapGroupsFirstOnly, &["605.3a"], &[FORD]),
    (M::CoupledTapGroupsUntied, &["605.3a"], &[FORD]),
];

const TIE: &str = "gx-core::control::activate::potential::coupled::tie";

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CoupledTapGroupsFirstOnly, TIE),
    (M::CoupledTapGroupsUntied, TIE),
];
