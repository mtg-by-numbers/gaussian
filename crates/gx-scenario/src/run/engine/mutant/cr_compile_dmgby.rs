// group: CrCompileDmgBy + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_dmgby`: the wrong compile of
//! "creatures dealt damage this way" (CR 120.3, 608.2c). A variant is a one-line
//! wrong branch in `gx-front` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    CrCompileDmgBy;
    /// "Creatures dealt damage this way", or with a counter put on them this way, names every
    /// creature, hurt or not (wrong, CR 120.3, 122.6, 608.2c).
    DamagedByEveryObject,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DamagedByEveryObject,
        &["120.6"],
        &["a-real-spell-pumps-only-the-creatures-it-dealt-damage"],
    ),
    (
        M::DamagedByEveryObject,
        &["122.6"],
        &["a-real-overloaded-spell-goads-only-what-it-put-a-counter-on", "a-real-overloaded-spell-doubles-only-the-counters-where-it-put-one"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::DamagedByEveryObject, "gx-front::lower::results")];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DamagedByEveryObject => "damaged-by-every-object",
    }
}
