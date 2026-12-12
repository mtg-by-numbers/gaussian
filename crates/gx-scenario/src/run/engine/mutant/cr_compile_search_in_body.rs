// group: CrCompileSearchInBody + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_search_in_body`: the wrong
//! lowering of a library search that is not the first instruction of its body
//! (CR 701.23, 608.2c), a `toggle::on("name")` branch in `gx-front`
//! ([`toggle`] names it).

group! {
    CrCompileSearchInBody;
    /// A move of found cards reads the first search the ability walked, so the
    /// cards of the second of two searches in turn go to the hand, not where
    /// the text puts them (wrong, CR 701.23a, 608.2c).
    SearchResultTakesFirstSearch,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SearchResultTakesFirstSearch,
    &["701.23"],
    &["two-players-search-in-turn-and-the-first-may-decline"],
)];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[(M::SearchResultTakesFirstSearch, "gx-front::lower::library")];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SearchResultTakesFirstSearch => "search-result-takes-first-search",
    }
}
