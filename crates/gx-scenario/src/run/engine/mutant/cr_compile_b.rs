//! `gx-scenario::run::engine::mutant::cr_compile_b`: lane B's wrong compiles, the wrong
//! engines that break the producer itself (docs/hld/16-scenarios.md, "Oracle
//! faces"). A variant is a one-line wrong branch in `gx-front` or
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it). To add one: add the
//! variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it) and a `HOMES` row, and the toggle call site.

group! {
    CrCompileB;
    /// An "if ..., X instead" self-replacement is compiled as its base effect
    /// alone: the `then` branch is replaced by the `otherwise` one (CR 616.1a).
    InsteadBranchDropped,
    /// A counted-size characteristic-defining ability is lowered as a layer 7c
    /// modifier instead of the layer 7a set (CR 604.3a, 613.4a).
    CdaSizeAsModifier,
    /// An anchored trigger tests the other word's index than its own anchor,
    /// so the unchosen word's ability functions (CR 614.12c).
    AnchorTestsOtherWord,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::InsteadBranchDropped,
    &["616.1a"],
    &["a-self-replacement-applies-before-another-replacement"],
),
(
    M::CdaSizeAsModifier,
    &["604.3a"],
    &["a-counted-size-cda-is-set-in-the-first-size-layer"],
),
(
    M::AnchorTestsOtherWord,
    &["614.12c"],
    &["a-chosen-anchor-word-ability-works-as-the-card-enters"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::InsteadBranchDropped, "gx-front::lower::flow"),
    (M::CdaSizeAsModifier, "gx-compile::cda"),
    (M::AnchorTestsOtherWord, "gx-compile::anchor"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::InsteadBranchDropped => "instead-branch-dropped",
        M::CdaSizeAsModifier => "cda-size-as-modifier",
        M::AnchorTestsOtherWord => "anchor-tests-other-word",
    }
}
