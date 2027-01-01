// group: BoundCount + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::bound_count`: the wrong compile of a
//! count of what each player controls inside a "for each player" loop
//! (CR 608.2c, 109.5), a branch in `gx-compile` behind `toggle::on("name")`
//! ([`toggle`] names it).

group! {
    BoundCount;
    /// Every seat is given the count of the ability's controller (wrong,
    /// CR 608.2c, 109.5): the loop reads "they control" as "you control".
    BoundCountIsControllers,
}

/// No mutation here is rule-wide: it applies to its scoped scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::BoundCountIsControllers,
    &["101.4"],
    &[
        "each-player-loses-life-for-the-creatures-they-control",
        "a-real-spell-has-each-opponent-sacrifice-the-greatest-of-their-own",
        "a-real-enchantment-has-opponents-sacrifice-and-those-who-cannot-discard",
    ],
), (
    M::BoundCountIsControllers,
    &["608.2h"],
    &[
        "a-real-sorcery-damages-each-player-and-their-creatures-by-their-own-number",
        "a-real-sorcery-makes-two-faeries-for-each-opponent-who-lost-a-creature",
    ],
)];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[(M::BoundCountIsControllers, "gx-compile::routine::bound_count")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::BoundCountIsControllers => "bound-count-is-controllers",
    }
}
