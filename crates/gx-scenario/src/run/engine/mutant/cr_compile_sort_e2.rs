// group: CrCompileSortE2 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_sort_e2`: wrong lowerings of
//! card text for rules of CR 700 to 717, each a one-line wrong branch behind
//! `toggle::on("name")` in `gx-front` ([`toggle`] names it), turned on while the
//! oracle card table is built (docs/hld/16-scenarios.md, "Oracle faces").

group! {
    CrCompileSortE2;
    /// A chapter that has the same effect as the one listed before it is left
    /// out of the Saga, so "I, II, III" lowers as chapter I alone (CR 715.2c).
    ChaptersWithOneEffectLowerOnce,
}

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ChaptersWithOneEffectLowerOnce,
    &["715.2c"],
    &["a-real-saga-with-one-effect-for-three-chapters-triggers-at-each"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ChaptersWithOneEffectLowerOnce, "gx-front::lower::saga")];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ChaptersWithOneEffectLowerOnce => "chapters-with-one-effect-lower-once",
    }
}
