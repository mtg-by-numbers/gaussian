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
    /// "All other creatures" are the tokens just created too (wrong, CR 701.8a, 400.7, 608.2c).
    OthersHoldTheCreated,
    /// "Any of those that are Walls" is a scan that finds a target no longer legal (wrong, CR 608.2b).
    IllegalTargetInTheSet,
    /// "A loyalty counter on it if it's a planeswalker" goes on whatever it is (wrong, CR 122.1, 608.2c).
    ArmOfATargetUntested,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const STEM: &str =
    "a-real-artifact-puts-every-graveyard-creature-onto-the-battlefield-as-black-zombies";

const ARRIVES: &str = "a-real-sorcery-destroys-all-creatures-and-returns-one-as-a-black-zombie";

const TARGETS: &str =
    "a-real-sorcery-returns-x-cards-and-with-six-or-more-they-are-four-four-creatures";

const OTHERS: &str = "a-real-spell-makes-five-tokens-and-destroys-all-other-creatures";

const ILLEGAL: [&str; 2] = [
    "a-real-spell-leaves-the-wall-that-is-no-longer-a-legal-target",
    "a-real-untap-of-two-words-of-targets-leaves-the-one-no-longer-legal",
];

const CREATURE: &str = "a-real-land-puts-one-counter-on-a-commander-that-is-a-creature";
const WALKER: &str = "a-real-land-puts-one-counter-on-a-commander-that-is-a-planeswalker";

const NIGHTMARES: &str = "a-real-copy-of-a-card-exiles-the-tokens-made-before-it-and-not-itself";

const ORC: &str = "a-real-orc-casts-two-of-the-cards-an-opponent-did-not-choose";
const ORC_STOPS: &str = "a-real-orc-casts-one-or-none-of-the-cards-an-opponent-did-not-choose";
const CADETS: &str = "a-real-sorcery-puts-counters-on-the-tokens-made-before-its-own-and-not-on-it";

const GIFT_HASTE: &str =
    "a-real-card-exiled-from-the-graveyard-comes-back-as-a-black-zombie-with-haste";

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EffectSkipped,
        &["613.1e", "701.8a", "611.2c"],
        &[STEM, ARRIVES, TARGETS],
    ),
    (M::EffectSkipped, &["707.9b"], &[GIFT_HASTE]),
    (M::ColourAddDropped, &["613.1e"], &[STEM]),
    (M::OthersHoldTheCreated, &["701.8a"], &[OTHERS]),
    (M::OthersHoldTheCreated, &["400.7"], &[NIGHTMARES]),
    (M::OthersHoldTheCreated, &["613.4c"], &[CADETS]),
    (M::OthersHoldTheCreated, &["406.1"], &[ORC, ORC_STOPS]),
    (M::IllegalTargetInTheSet, &["608.1"], &ILLEGAL),
    (M::ArmOfATargetUntested, &["122.1a"], &[CREATURE]),
    (M::ArmOfATargetUntested, &["122.1e"], &[WALKER]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EffectSkipped, "gx-compile::effects"),
    (M::ColourAddDropped, "gx-compile::cda"),
    (M::OthersHoldTheCreated, "gx-compile::routine::each_obj"),
    (M::IllegalTargetInTheSet, "gx-compile::routine::each_obj"),
    (M::ArmOfATargetUntested, "gx-compile::routine::each_obj"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EffectSkipped => "created-effect-skipped",
        M::ColourAddDropped => "effect-colour-add-dropped",
        M::OthersHoldTheCreated => "others-hold-the-created",
        M::IllegalTargetInTheSet => "illegal-target-in-the-set",
        M::ArmOfATargetUntested => "arm-of-a-target-untested",
    }
}
