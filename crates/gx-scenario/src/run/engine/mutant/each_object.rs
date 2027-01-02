// group: EachObject + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::each_object`: the wrong lowerings and compiles of an instruction done
//! for each object of a set (CR 608.2c, 608.2f, 608.2h), each a branch behind
//! `toggle::on("name")` ([`toggle`] names it).

#![allow(clippy::enum_variant_names)]

group! {
    EachObject;
    /// The body is done for the first object only (wrong, CR 608.2c).
    EachObjectRunsOnce,
    /// The passes happen one after another (wrong, CR 608.2f).
    EachObjectOneAtATime,
    /// The controller of an object an earlier step moved is read where the object is now, so
    /// it is its owner (wrong, CR 608.2h).
    EachObjectControllerNow,
    /// "Each of those creatures you don't control" is each of those creatures (wrong, CR 608.2c).
    EachTappedOfAnyKind,
    /// "Up to one target" beside a run word needs its target (CR 601.2c).
    OneBeforeRunIsRequired,
    /// A word moved behind another target may take the target that had to be another (CR 115.3).
    MovedWordRepeatsTheOther,
    /// The set of the run word's picks and other targets is compiled without the others (CR 608.2c).
    RunUnionDropsOthers,
    /// "A card for each one they gained control of": a card for each pick, gained or not (CR 608.2c).
    DrawsForWhatWasNotGained,
    /// "That player gains control of" each of a set: none of them is given (CR 613.1b).
    BoundObjectNotGiven,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it. The set a loop
/// goes through is found once, as the instruction begins (CR 608.2h): each of its objects gets
/// its pass, and no pass sees what another made.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EachObjectRunsOnce,
        &["608.2h"],
        &[
            "a-real-spell-puts-an-aura-token-on-each-creature-of-the-opponents",
            "a-real-spell-has-each-enchantment-damage-its-controller-and-each-aura-its-host",
            "a-real-spell-puts-an-aura-token-on-each-of-two-targets",
        ],
    ),
    (
        M::EachObjectOneAtATime,
        &["608.2h"],
        &["a-real-spell-puts-every-aura-token-in-at-once"],
    ),
    (
        M::EachObjectControllerNow,
        &["608.2h"],
        &["a-real-artifact-has-the-last-controller-of-each-permanent-it-exiled-draw"],
    ),
    (
        M::EachTappedOfAnyKind,
        &["603.3d", "601.2c"],
        &[
            "a-real-entry-trigger-taps-exactly-as-many-targets-as-its-source-was-cast-with",
            "a-real-sorcery-taps-nine-creatures-and-burns-those-that-fly",
        ],
    ),
    (
        M::OneBeforeRunIsRequired,
        &["601.2c"],
        &["a-real-ooze-takes-no-artifact-and-nine-creatures"],
    ),
    (
        M::MovedWordRepeatsTheOther,
        &["601.2c"],
        &["a-real-nine-enchanted-creatures-and-one-other-each-deal-their-own-damage"],
    ),
    (
        M::RunUnionDropsOthers,
        &["601.2c"],
        &["a-real-nine-enchanted-creatures-and-one-other-each-deal-their-own-damage"],
    ),
    (
        M::DrawsForWhatWasNotGained,
        &["601.2c"],
        &["a-real-bird-draws-nothing-when-the-opponent-gains-nothing"],
    ),
    (
        M::BoundObjectNotGiven,
        &["601.2c"],
        &["a-real-bird-gives-ten-permanents-to-an-opponent-and-draws-for-those-that-went"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EachObjectRunsOnce, "gx-compile::routine::each_object"),
    (M::EachObjectOneAtATime, "gx-compile::routine::each_object"),
    (
        M::EachObjectControllerNow,
        "gx-compile::routine::each_object",
    ),
    (M::EachTappedOfAnyKind, "gx-front::lower::xrun"),
    (M::OneBeforeRunIsRequired, "gx-front::lower::xrun"),
    (M::MovedWordRepeatsTheOther, "gx-front::lower::xrun"),
    (M::RunUnionDropsOthers, "gx-compile::routine::word"),
    (M::DrawsForWhatWasNotGained, "gx-front::lower::xrun"),
    (M::BoundObjectNotGiven, "gx-compile::routine::seam::gain_control"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::EachObjectRunsOnce => "each-object-runs-once",
        M::EachObjectOneAtATime => "each-object-one-at-a-time",
        M::EachObjectControllerNow => "each-object-controller-now",
        M::EachTappedOfAnyKind => "each-tapped-of-any-kind",
        M::OneBeforeRunIsRequired => "one-before-run-is-required",
        M::MovedWordRepeatsTheOther => "moved-word-repeats-the-other",
        M::RunUnionDropsOthers => "run-union-drops-others",
        M::DrawsForWhatWasNotGained => "draws-for-what-was-not-gained",
        M::BoundObjectNotGiven => "bound-object-not-given",
    }
}
