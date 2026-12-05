//! `gx-scenario::run::engine::mutant::cr_compile_kw2a`: keyword wrong
//! compiles (prowess, reinforce), the wrong engines that break the producer
//! itself (docs/hld/16-scenarios.md, "Oracle faces"). A variant is a one-line
//! wrong branch in `gx-front` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`] names it). To add one:
//! add the variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the
//! scenario stems that must fail on it) and a `HOMES` row, and the toggle call
//! site.

group! {
    CrCompileKw2a;
    /// Prowess triggers on every spell its controller casts, creature spells
    /// too (wrong, CR 702.108a).
    ProwessHearsCreatureSpells,
    /// Reinforce N puts N + 1 +1/+1 counters on the target (wrong, CR 702.77a).
    ReinforceOneExtraCounter,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProwessHearsCreatureSpells,
        &["702.108a"],
        &["prowess-pumps-only-on-a-noncreature-spell"],
    ),
    (
        M::ReinforceOneExtraCounter,
        &["702.77a"],
        &["reinforce-discards-the-card-for-counters-on-a-creature"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ProwessHearsCreatureSpells, "gx-front::lower::mech"),
    (M::ReinforceOneExtraCounter, "gx-front::lower::mech"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ProwessHearsCreatureSpells => "prowess-hears-creature-spells",
        M::ReinforceOneExtraCounter => "reinforce-one-extra-counter",
    }
}
