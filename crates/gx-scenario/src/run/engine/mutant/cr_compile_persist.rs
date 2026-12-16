// group: CrCompilePersist + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_persist`: the wrong compile of mana that does not
//! empty as steps end (CR 106.4, 611.2a). A variant is a one-line wrong branch in `gx-compile`
//! behind `toggle::on("name")`, turned on while the scenario's `oracle` card table is built
//! ([`toggle`] names it).

group! {
    CrCompilePersist;
    /// The persisting production's words keep class 0, so its mana empties as any other (wrong,
    /// CR 106.4, 611.2a).
    PersistingWordsPlain,
    /// The persisting counted production's words keep class 0 (wrong, CR 106.4, 611.2a).
    CountedWordsPlain,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must kill on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PersistingWordsPlain,
        &["106.4"],
        &["a-real-attack-trigger-mana-stays-until-the-cleanup-step"],
    ),
    (
        M::CountedWordsPlain,
        &["106.4"],
        &["a-real-counted-mana-stays-through-the-next-step"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PersistingWordsPlain, "gx-compile::routine::mana::persist"),
    (M::CountedWordsPlain, "gx-compile::routine::mana::persist"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PersistingWordsPlain => "mana-persists-plain",
        M::CountedWordsPlain => "mana-persists-counted-plain",
    }
}
