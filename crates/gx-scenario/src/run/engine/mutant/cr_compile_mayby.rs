// group: CrCompileMayBy + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_mayby`: the wrong compile of
//! "[another player] may ..." (CR 608.2d). A variant is a one-line wrong
//! branch in `gx-compile` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileMayBy;
    /// The question "may ..." goes to the ability's controller, whoever the
    /// text names as the one who decides (wrong, CR 608.2d).
    MayByControllerDecides,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::MayByControllerDecides,
    &["608.2d"],
    &[
        "another-player-who-may-search-is-the-one-asked-not-the-caster",
        "each-player-is-asked-in-turn-order-whether-to-search",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::MayByControllerDecides, "gx-compile::routine::flow")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayByControllerDecides => "may-by-controller-decides",
    }
}
