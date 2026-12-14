// group: M1pManaEach + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_mana_each`: the wrong compiles of one
//! mana for each of a counted amount, each unit of a type its controller picks
//! (CR 106.1, 106.4). A variant is a one-line wrong branch in `gx-compile`
//! behind `toggle::on("name")`, turned on while the scenario's `oracle` card
//! table is built ([`toggle`] names it).

group! {
    M1pManaEach;
    /// The pick is made once whatever the count is: one unit is added, not one
    /// for each (wrong, CR 106.4).
    ManaEachPickOnce,
    /// Every unit is the first type of the pick: the others are never added
    /// (wrong, CR 106.1).
    ManaEachFirstTypeOnly,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ManaEachPickOnce,
        &["106.4"],
        &["a-pick-for-each-permanent-destroyed-adds-each-colour"],
    ),
    (
        M::ManaEachFirstTypeOnly,
        &["106.4"],
        &["a-pick-for-each-permanent-destroyed-adds-each-colour"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ManaEachPickOnce, "gx-compile::routine::mana::each"),
    (M::ManaEachFirstTypeOnly, "gx-compile::routine::mana::each"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ManaEachPickOnce => "mana-each-pick-once",
        M::ManaEachFirstTypeOnly => "mana-each-first-type-only",
    }
}
