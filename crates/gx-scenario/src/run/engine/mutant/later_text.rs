// group: LaterText + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::later_text`: the engine point for the
//! text a resolving spell still owes when it is gone from the stack (CR
//! 608.2m): a fused spell's right half and spliced texts. A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points").

group! {
    LaterText;
    /// A resolving spell that left the stack, or left the game with its
    /// caster, loses the parts of its text not begun, and a fused spell the
    /// rest of the half that runs (wrong, CR 608.2m, 702.102d, 702.47b).
    LaterTextLost,
    /// A part of the text kept for a spell that stayed runs a second time (wrong, CR 702.102d).
    LaterTextTwice,
    /// The choice that a spliced card's text asks is passed over (wrong, CR 702.47b).
    SplicedChoiceSkipped,
    /// A copy of a spliced spell has none of the texts spliced onto it (wrong, CR 707.10).
    CopyDropsSplicedTexts,
    /// A fused split spell is never offered a splice (wrong, CR 702.47a, 702.102b).
    FusedSpellTakesNoSplice,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LaterTextLost, "later-text-lost"),
    (M::LaterTextTwice, "later-text-twice"),
    (M::SplicedChoiceSkipped, "spliced-choice-skipped"),
    (M::CopyDropsSplicedTexts, "copy-drops-spliced-texts"),
    (M::FusedSpellTakesNoSplice, "fused-spell-takes-no-splice"),
];

/// No point is rule-wide: it is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SplicedChoiceSkipped,
    &["702.47b"],
    &[
        "a-real-spliced-text-asks-its-own-choice-and-sacrifices-the-creature-at-the-next-end-step",
        "two-copies-of-a-real-splice-card-ask-one-choice-each",
    ],
), (
    M::LaterTextTwice,
    &["702.102d"],
    &["a-right-half-that-exiles-its-spell-happens-once"],
), (
    M::LaterTextLost,
    &["702.47b", "800.4"],
    &[
        "a-spell-that-shuffles-itself-away-still-follows-the-text-spliced-onto-it",
        "a-caster-leaves-as-the-right-half-of-their-fused-spell-asks-and-it-goes-on",
        "a-caster-leaves-in-the-left-half-of-their-fused-spell-and-the-right-half-resolves",
        "a-caster-leaves-at-the-question-of-their-spell-and-its-spliced-damage-is-dealt",
        "a-caster-leaves-at-the-question-of-their-spell-and-its-spliced-damage-kills-its-target",
    ],
), (
    M::CopyDropsSplicedTexts,
    &["707.10"],
    &[
        "a-copy-of-a-spliced-spell-may-choose-a-new-target",
        "a-copy-of-a-spliced-spell-may-choose-a-new-target-for-the-spliced-text-alone",
        "a-copy-of-a-spliced-spell-does-both-texts-after-the-original-is-countered",
        "a-copy-of-a-copy-of-a-spliced-spell-does-both-texts",
        "a-spliced-spell-is-copied-for-each-other-creature-its-spliced-text-could-target",
        "a-copy-of-a-spell-with-two-spliced-cards-does-them-in-the-chosen-order",
        "a-copy-of-a-fused-spell-with-a-splice-does-all-three-texts",
    ],
), (
    M::FusedSpellTakesNoSplice,
    &["702.102d"],
    &["fuse-a-real-fused-spell-does-left-right-and-then-the-spliced-text"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LaterTextLost, "gx-core::control::resolve::later"),
    (M::LaterTextTwice, "gx-core::control::resolve::later"),
    (M::SplicedChoiceSkipped, "gx-core::exec::choice"),
    (M::CopyDropsSplicedTexts, "gx-core::exec"),
    (M::FusedSpellTakesNoSplice, "gx-core::control::cast::splice"),
];
