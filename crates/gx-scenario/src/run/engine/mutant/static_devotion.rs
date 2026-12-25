// group: StaticDevotion + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::static_devotion`: the wrong engines of a static ability
//! that applies by its controller's devotion (CR 611.3a, 700.5): a wrong compile ([`toggle`])
//! and an engine point ([`POINTS`], debug builds only).

group! {
    StaticDevotion;
    /// Mana symbols of every colour count, not only of those named (wrong, CR 700.5).
    AnyColourCounts,
    /// The mana cost of the permanent with the ability does not count (wrong, CR 700.5).
    OwnCostSkipped,
}

/// The `gx_state::mutant::on` name of the engine point.
pub const POINTS: &[(M, &str)] = &[(M::OwnCostSkipped, "static-devotion-skips-its-source")];

/// No wrong engine here is rule-wide: each is scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// CR ids and the scenario file stems each wrong engine must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyColourCounts,
        &["700.5"],
        &["a-real-god-is-a-creature-only-with-enough-devotion"],
    ),
    (
        M::OwnCostSkipped,
        &["700.5"],
        &["a-real-god-is-a-creature-only-with-enough-devotion"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyColourCounts, "gx-compile::statics"),
    (M::OwnCostSkipped, "gx-view::chars::scope"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AnyColourCounts => Some("devotion-gate-any-colour"),
        M::OwnCostSkipped => None,
    }
}
