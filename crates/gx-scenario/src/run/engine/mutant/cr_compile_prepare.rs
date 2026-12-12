// group: CrCompilePrepare + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_prepare`: wrong compiles of the
//! prepare layout's cards (CR 723), the wrong engines that break the producer
//! itself (docs/hld/16-scenarios.md, "Oracle faces"). A variant is a one-line
//! wrong branch in `gx-compile` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`] names it). To add one: add
//! the variant to `group!`, a `toggle` arm (and its arm in
//! `cr_compile::compile_toggle`), a `SCOPED` row and a `HOMES` row, and the
//! toggle call site.

group! {
    CrCompilePrepare;
    /// A real card's "becomes prepared" compiles to no designation: the
    /// permanent never becomes prepared and no copy of its prepare spell is
    /// made (wrong, CR 723.3a).
    PrepareCompiledUndesignated,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PrepareCompiledUndesignated,
    &["723.3a"],
    &["a-real-prepare-card-becomes-prepared-on-its-trigger-and-offers-its-spell-copy"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::PrepareCompiledUndesignated,
    "gx-compile::routine::prepared",
)];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PrepareCompiledUndesignated => "prepare-compiled-undesignated",
    }
}
