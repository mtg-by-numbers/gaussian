// group: M1pManaBundles + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_mana_bundles`: the wrong compile of
//! a mana ability's choice among bundles (CR 106.1, 605.1a). A variant is a
//! one-line wrong branch in `gx-compile` behind `toggle::on("name")`, turned
//! on while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    M1pManaBundles;
    /// A choice among bundles of mana makes the first bundle only: the land
    /// has no ability for the others (wrong, CR 106.1, 605.1a).
    ManaBundleFirstOnly,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ManaBundleFirstOnly,
    &["605.3b"],
    &[
        "a-real-filter-land-makes-each-pair",
        "a-real-lake-adds-two-mana-in-any-combination-of-three-colours",
        "a-real-forest-is-sacrificed-for-three-mana-of-two-colours",
        "a-real-lumberjack-taps-a-forest-and-then-sacrifices-it",
        "a-real-bride-adds-green-or-white-for-each-other-creature",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ManaBundleFirstOnly, "gx-compile::routine::mana_choices")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ManaBundleFirstOnly => "mana-bundle-first-only",
    }
}
