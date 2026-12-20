// group: KwActHeard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::kw_act_heard`: wrong engines for the keyword
//! actions that are heard even when some or all of their steps were impossible
//! (CR 701.22d, 701.25d, 701.44b, 701.47b; #2394). An engine point in `gx-core`
//! (`POINTS`) or a wrong compile (`toggle`, read by `cr_compile`'s
//! `compile_toggle`); compiled in a debug build only.

group! {
    KwActHeard;
    /// A scry or surveil of an empty library is not heard (wrong, CR 701.22d,
    /// 701.25d).
    LookEmptyLibraryNotHeard,
    /// A permanent that explored is not heard (wrong, CR 701.44b).
    ExploreEventDropped,
    /// A player who amassed is not heard (wrong, CR 701.47b).
    AmassNotHeard,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::LookEmptyLibraryNotHeard, "look-empty-library-not-heard")];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExploreEventDropped => Some("explore-not-heard"),
        M::AmassNotHeard => Some("amass-not-heard"),
        M::LookEmptyLibraryNotHeard => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: the CR ids and the scenario stems each must kill
/// on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LookEmptyLibraryNotHeard,
        &["701.22d", "701.25d"],
        &[
            "a-scry-of-an-empty-library-is-still-heard",
            "a-surveil-of-an-empty-library-is-still-heard",
            "a-real-scry-of-an-empty-library-is-still-heard",
            "a-real-surveil-of-an-empty-library-is-still-heard",
        ],
    ),
    (
        M::ExploreEventDropped,
        &["701.44b"],
        &["a-real-explore-of-an-empty-library-is-still-heard"],
    ),
    (
        M::AmassNotHeard,
        &["701.47b"],
        &["a-real-amass-is-heard-once-the-army-grows"],
    ),
];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[
    (M::LookEmptyLibraryNotHeard, "gx-core::exec::library"),
    (M::ExploreEventDropped, "gx-compile::routine::seam::explore"),
    (M::AmassNotHeard, "gx-compile::routine::seam::amass"),
];
