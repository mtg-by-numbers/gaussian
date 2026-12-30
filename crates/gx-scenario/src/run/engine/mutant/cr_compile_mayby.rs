// group: CrCompileMayBy + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_mayby`: the wrong compile of
//! "[another player] may ..." and of an optional payment a named player
//! makes (CR 608.2d, 118.12). A variant is a one-line wrong
//! branch in `gx-compile` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileMayBy;
    /// The question "may ..." goes to the ability's controller, whoever the
    /// text names as the one who decides (wrong, CR 608.2d).
    MayByControllerDecides,
    /// An optional one-object payment by a player the ability names is asked
    /// as a yes or no first even when that player is the ability's controller,
    /// not one pick list with DONE (wrong, CR 608.2d, 118.12).
    PayerPickYesNo,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MayByControllerDecides,
        &["608.2d", "701.55d"],
        &[
            "another-player-who-may-search-is-the-one-asked-not-the-caster",
            "each-player-is-asked-in-turn-order-whether-to-search",
            "a-real-villainous-choice-is-faced-by-each-opponent-in-turn",
            "a-real-permanent-its-owner-puts-on-top-of-their-library-costs-them-life",
        ],
    ),
    (
        M::PayerPickYesNo,
        &["608.2d"],
        &[
            "a-real-optional-sacrifice-by-the-caster-is-one-pick-list",
            "a-real-optional-sacrifice-picked-by-the-caster-pays-and-offers-the-copy",
            "a-real-optional-sacrifice-declined-by-the-caster-offers-no-copy",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MayByControllerDecides, "gx-compile::routine::flow"),
    (M::PayerPickYesNo, "gx-compile::routine::pay_chosen"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayByControllerDecides => "may-by-controller-decides",
        M::PayerPickYesNo => "payer-pick-yes-no",
    }
}
