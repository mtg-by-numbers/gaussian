// group: CrCompilePopulate + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_populate`: the wrong compiles
//! of populate (CR 701.36a, 707.2), each a `toggle::on("name")` branch in
//! `gx-compile::routine::populate` ([`toggle`] names it), turned on while the
//! scenario's `oracle` card table is built.

group! {
    CrCompilePopulate;
    /// Populate asks nothing: the first creature token of the zone is the one
    /// copied, whatever else the player controls (wrong, CR 701.36a).
    PopulateFirstToken,
    /// The copy also gets the counters the chosen token carries (wrong,
    /// CR 707.2: a copy takes copiable values only).
    PopulateCopiesCounters,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PopulateFirstToken,
        &["701.36a"],
        &["a-real-populate-copies-the-token-you-choose"],
    ),
    (
        M::PopulateCopiesCounters,
        &["701.36a"],
        &["a-real-populate-copy-has-no-counters"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PopulateFirstToken, "gx-compile::routine::populate"),
    (M::PopulateCopiesCounters, "gx-compile::routine::populate"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PopulateFirstToken => "populate-first-token",
        M::PopulateCopiesCounters => "populate-copies-counters",
    }
}
