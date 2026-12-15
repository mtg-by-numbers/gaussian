// group: CrCompileWordLibrary + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_word_library`: the wrong compile
//! of a word of targeted cards put into a library together (CR 401.4). A
//! variant is a one-line wrong branch in `gx-compile` behind `toggle::on("name")`,
//! turned on while the scenario's `oracle` card table is built ([`toggle`]
//! names it).

group! {
    CrCompileWordLibrary;
    /// Targeted cards put on a library together stay in the order of their
    /// targets: the owner is not asked to arrange them (wrong, CR 401.4).
    TargetWordLibraryNoOrder,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TargetWordLibraryNoOrder,
    &["401.4"],
    &[
        "targeted-cards-put-on-top-together-are-ordered-by-their-owner",
        "target-players-graveyard-cards-put-on-top-are-ordered-by-their-owner",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::TargetWordLibraryNoOrder,
    "gx-compile::routine::word_library",
)];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TargetWordLibraryNoOrder => "target-word-library-no-order",
    }
}
