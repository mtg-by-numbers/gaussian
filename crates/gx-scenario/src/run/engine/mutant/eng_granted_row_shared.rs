// group: EngGrantedRowShared + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_granted_row_shared`: the wrong
//! compile of a grant that names a row the card prints too (CR 113.10a,
//! 605.1a). A variant is a one-line wrong branch in `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    EngGrantedRowShared;
    /// Every shared grant names the first printed row, so a land is given one
    /// colour only, whichever it was meant to have (wrong, CR 605.1a).
    GrantedRowSharedNamesFirst,
    /// A static that gives its objects riot or read ahead compiles no
    /// entry grant, so nothing is asked as they enter (wrong, CR 113.10, 614.1c).
    GrantedChoiceDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GrantedRowSharedNamesFirst,
        &["113.10a"],
        &["a-printed-and-granted-mana-ability-are-one-row-per-colour"],
    ),
    (
        M::GrantedChoiceDropped,
        &["702.155a", "614.1c"],
        &["a-real-granter-gives-read-ahead-to-the-sagas-its-controller-casts"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::GrantedRowSharedNamesFirst,
        "gx-compile::layout::granted",
    ),
    (M::GrantedChoiceDropped, "gx-compile::enter"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::GrantedRowSharedNamesFirst => "granted-row-shared-names-first",
        M::GrantedChoiceDropped => "granted-choice-dropped",
    }
}
