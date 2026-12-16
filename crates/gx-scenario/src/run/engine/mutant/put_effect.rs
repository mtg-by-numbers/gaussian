// group: PutEffect + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::put_effect`: the wrong compile of an
//! effect on the objects an earlier instruction put onto the battlefield
//! (CR 400.7, 611.2c, 613.1d, 613.1e). A variant is a one-line wrong branch in
//! `gx-compile` behind `toggle::on("name")`, turned on while the scenario's
//! `oracle` card table is built ([`toggle`] names it).

group! {
    PutEffect;
    /// The effect on the arrivals is made and applies to none of them
    /// (wrong, CR 611.2c).
    EffectSkipped,
    /// An added colour of the effect adds none: the arrivals gain their types
    /// only (wrong, CR 613.1e).
    ColourAddDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const STEM: &str = "a-real-artifact-puts-every-graveyard-creature-onto-the-battlefield-as-black-zombies";

const ARRIVES: &str = "a-real-sorcery-destroys-all-creatures-and-returns-one-as-a-black-zombie";

const TARGETS: &str = "a-real-sorcery-returns-x-cards-and-with-six-or-more-they-are-four-four-creatures";

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EffectSkipped, &["613.1e", "701.8a", "611.2c"], &[STEM, ARRIVES, TARGETS]),
    (M::ColourAddDropped, &["613.1e"], &[STEM]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EffectSkipped, "gx-compile::effects"),
    (M::ColourAddDropped, "gx-compile::cda"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EffectSkipped => "created-effect-skipped",
        M::ColourAddDropped => "effect-colour-add-dropped",
    }
}
