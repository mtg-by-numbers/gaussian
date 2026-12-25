// group: CrCompileLess + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_less`: a wrong compile of a gain
//! of life that becomes a loss (CR 119.3, 614.1a). The variant is a one-line wrong branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileLess;
    /// Life that would be gained is lost: only the gain is dropped (wrong, CR 614.1a).
    GainBecomesNothing,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GainBecomesNothing,
        &["614.1a"],
        &["a-real-enchantment-makes-an-opponents-life-gain-a-loss"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GainBecomesNothing, "gx-compile::replace::less"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::GainBecomesNothing => "gain-becomes-nothing",
    }
}
