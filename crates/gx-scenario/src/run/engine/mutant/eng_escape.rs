// group: EngEscape + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_escape`: wrong engines for escape
//! (CR 702.138), disturb (CR 702.146) and harmonize (CR 702.180). Each variant turns on a cold
//! `gx_state::mutant::on` point in `gx-core`'s cast origin that breaks one half of what the id says.
//! Compiled in a debug build only.

group! {
    EngEscape;
    /// An escape cast pays no exile of other graveyard cards (CR 702.138a).
    NoExile,
    /// An escape cast pays the card's printed mana cost, not the escape cost
    /// (CR 702.138a, 118.9).
    PrintedCost,
    /// The card being cast counts as one of the other cards to exile (CR
    /// 702.138a).
    CountsItself,
    /// A permanent that escaped is not marked as such (CR 702.138b).
    NotMarked,
    /// A permanent cast from the hand is marked as escaped too (CR 702.138b).
    MarkedFromHand,
    /// A card with disturb is tested as its front face, so its back Aura is offered with nothing
    /// to enchant (CR 702.146a, 712.8c).
    DisturbTestsFrontFace,
    /// The creature tapped for harmonize takes nothing off the cost (CR 702.180a).
    HarmonizeReducesNothing,
    /// The creature tapped for harmonize still makes mana for the cast (CR 702.180a, 601.2h).
    HarmonizeTapMakesMana,
    /// A target whose tax only the tapped creature's power pays is not offered (CR 702.180a).
    HarmonizeTargetIgnoresTap,
    /// The highest X does not count the creature that can be tapped (CR 107.3a, 702.180a).
    HarmonizeXIgnoresTap,
    /// A copy of a spell was cast as the spell was: it escaped or was foretold too (CR 707.10, 702.138b, 702.143c).
    CopyWasCastToo,
    /// Haunt's delayed trigger fires even after the haunting card has left exile (wrong, CR 702.55c).
    HauntTriggersAfterLeavingExile,
    /// A haunting card's exiled trigger uses the haunt ability's controller instead of the card's owner
    /// (wrong, CR 702.55c, 113.8).
    HauntTriggerUsesAbilityController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NoExile, "escape-no-exile"),
    (M::PrintedCost, "escape-printed-cost"),
    (M::CountsItself, "escape-counts-itself"),
    (M::NotMarked, "escape-not-marked"),
    (M::MarkedFromHand, "escape-marked-from-hand"),
    (M::DisturbTestsFrontFace, "disturb-tests-front-face"),
    (M::HarmonizeReducesNothing, "harmonize-tap-reduces-nothing"),
    (M::HarmonizeTapMakesMana, "harmonize-tap-makes-mana"),
    (M::HarmonizeTargetIgnoresTap, "harmonize-target-ignores-tap"),
    (M::HarmonizeXIgnoresTap, "harmonize-x-ignores-tap"),
    (M::CopyWasCastToo, "copy-was-cast-too"),
    (M::HauntTriggersAfterLeavingExile, "haunt-triggers-after-leaving-exile"),
    (M::HauntTriggerUsesAbilityController, "haunt-trigger-uses-ability-controller"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CountsItself => Some("escape-exiles-any-card"),
        _ => None,
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NoExile,
        &["702.138a"],
        &["a-real-escape-creature-casts-from-the-graveyard-exiling-other-cards"],
    ),
    (
        M::PrintedCost,
        &["702.138a"],
        &["a-real-escape-creature-casts-from-the-graveyard-exiling-other-cards"],
    ),
    (
        M::CountsItself,
        &["702.138a"],
        &["a-real-escape-creature-is-not-offered-with-too-few-other-cards"],
    ),
    (
        M::NotMarked,
        &["702.138b"],
        &["a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not"],
    ),
    (
        M::NotMarked,
        &["702.138c"],
        &["a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not"],
    ),
    (
        M::MarkedFromHand,
        &["702.138b"],
        &["a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not"],
    ),
    (
        M::MarkedFromHand,
        &["702.138c"],
        &["a-real-escaped-creature-enters-with-counters-and-one-cast-from-hand-does-not"],
    ),
    (
        M::DisturbTestsFrontFace,
        &["702.146a"],
        &["a-real-disturb-aura-needs-a-creature-to-target"],
    ),
    (
        M::HarmonizeReducesNothing,
        &["702.180a"],
        &["a-real-harmonize-spell-is-cast-with-a-creature-its-mana-cannot-do-without"],
    ),
    (
        M::HarmonizeTapMakesMana,
        &["702.180a"],
        &["a-real-harmonize-creature-tapped-is-not-sacrificed-for-the-mana-of-the-same-cast"],
    ),
    (
        M::HarmonizeTargetIgnoresTap,
        &["702.180a"],
        &["a-real-harmonize-spell-can-target-what-the-tapped-creature-pays-the-tax-of"],
    ),
    (
        M::HarmonizeXIgnoresTap,
        &["702.180a"],
        &[
            "a-real-harmonize-cost-with-x-of-three-paid-by-a-tapped-creature-exiles-x-cards",
            "a-real-creature-tapped-for-harmonize-pays-for-the-x",
        ],
    ),
    (
        M::CopyWasCastToo,
        &["707.10", "702.143c"],
        &[
            "a-real-copy-of-an-escaped-creature-spell-did-not-escape",
            "a-real-copy-of-a-titan-that-escaped-is-sacrificed",
            "a-real-instant-looks-at-two-cards-only-if-it-was-foretold",
            "a-real-copy-of-a-spell-cast-from-a-graveyard-by-its-own-permission-gets-no-counter",
        ],
    ),
    (
        M::HauntTriggersAfterLeavingExile,
        &["702.55c"],
        &["a-real-haunt-creature-exiles-and-triggers-only-while-in-exile"],
    ),
    (
        M::HauntTriggerUsesAbilityController,
        &["702.55c"],
        &["a-real-stolen-haunt-creature-owner-gets-tokens"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NoExile, "gx-core::control::cast::origin"),
    (M::PrintedCost, "gx-core::control::cast::origin"),
    (M::CountsItself, "gx-core::control::cast"),
    (M::NotMarked, "gx-core::control::cast::origin"),
    (M::MarkedFromHand, "gx-core::control::cast::origin"),
    (M::DisturbTestsFrontFace, "gx-core::control::cast::origin"),
    (M::HarmonizeReducesNothing, "gx-core::control::cast::origin"),
    (M::HarmonizeTapMakesMana, "gx-core::control::cast::origin"),
    (M::HarmonizeTargetIgnoresTap, "gx-core::control::cast::origin"),
    (M::HarmonizeXIgnoresTap, "gx-core::control::cast::origin"),
    (M::CopyWasCastToo, "gx-state::facts"),
    (M::HauntTriggersAfterLeavingExile, "gx-core::trigger::observe"),
    (M::HauntTriggerUsesAbilityController, "gx-core::exec::delay"),
];
