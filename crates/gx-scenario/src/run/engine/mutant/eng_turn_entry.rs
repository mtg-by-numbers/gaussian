// group: EngTurnEntry + HOMES + SCOPED + POINTS
//! Engine points for transform-time modifiers on `SetFace` (CR 701.27i, 701.28a), and for what happens as a
//! permanent is turned face up (CR 708.11), is cast face down (CR 708.4) or devours (CR 702.82c).

group! {
    EngTurnEntry;
    /// Counters emit in a later batch, so transform triggers miss them (CR 701.27i, 701.27f).
    AfterFlip,
    /// Reads the face turned away from instead of the face turned to (CR 701.27i, 701.27a).
    ReadsOldFace,
    /// Entering transformed also applies transform-time modifiers (CR 701.27i, 712.11a).
    OnEnterTransformed,
    /// Transform-time choice asks the proposer instead of the controller (CR 701.27i, 614.12a).
    ChoiceAsksProposer,
    /// Convert skips transform-time modifiers (CR 701.28, 701.27i).
    TransformOnly,
    /// What is to happen as a permanent is turned face up does not (CR 708.11).
    TurnedUpSaysNothing,
    /// A permanent counts itself among the others as it is turned face up (CR 708.11).
    TurnedUpCountsItself,
    /// It does so even if an effect takes its abilities (CR 708.11, 613.1f).
    TurnedUpKeepsLostAbilities,
    /// A face-down copy does what its own card says as it is turned face up (CR 708.10).
    TurnedUpCopyReadsItsCard,
    /// The X of a card is asked and paid for as it is cast face down (CR 107.3a, 708.4).
    FaceDownCastAsksForX,
    /// A devour that names another quality sacrifices creatures (CR 702.82c).
    DevourQualityIsCreatures,
}

pub const POINTS: &[(M, &str)] = &[
    (M::AfterFlip, "turn-entry-after-flip"),
    (M::ReadsOldFace, "turn-entry-reads-old-face"),
    (M::OnEnterTransformed, "turn-entry-on-enter-transformed"),
    (M::ChoiceAsksProposer, "turn-choice-asks-proposer"),
    (M::TransformOnly, "turn-entry-transform-only"),
    (M::TurnedUpSaysNothing, "turned-up-says-nothing"),
    (M::TurnedUpCountsItself, "turned-up-counts-itself"),
    (M::TurnedUpKeepsLostAbilities, "turned-up-keeps-lost-abilities"),
    (M::TurnedUpCopyReadsItsCard, "turned-up-copy-reads-its-card"),
    (M::FaceDownCastAsksForX, "face-down-cast-asks-for-x"),
    (M::DevourQualityIsCreatures, "devour-quality-is-creatures"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AfterFlip,
        &["701.27i", "701.27f"],
        &["as-this-transforms-counters-apply-during-the-flip"],
    ),
    (
        M::ReadsOldFace,
        &["701.27i", "701.27a"],
        &["as-this-transforms-reads-the-face-turned-to"],
    ),
    (
        M::OnEnterTransformed,
        &["701.27i"],
        &["entering-transformed-is-not-transforming"],
    ),
    (
        M::ChoiceAsksProposer,
        &["701.27i", "614.12a", "607.2"],
        &["as-this-transforms-choice-is-the-controllers"],
    ),
    (
        M::TransformOnly,
        &["701.28", "701.27i"],
        &["converting-applies-as-this-transforms"],
    ),
    (
        M::TurnedUpSaysNothing,
        &["708.11"],
        &[
            "a-real-creature-gets-five-counters-as-it-is-turned-face-up-and-leaves-a-snake-for-each",
            "a-real-disguised-creature-gets-four-counters-as-it-is-turned-face-up",
        ],
    ),
    (
        M::TurnedUpSaysNothing,
        &["614.1a"],
        &["a-real-counter-doubler-doubles-the-counters-of-a-creature-turned-face-up"],
    ),
    (
        M::TurnedUpCountsItself,
        &["708.11"],
        &["a-real-creature-counts-the-other-creatures-as-it-is-turned-face-up"],
    ),
    (
        M::TurnedUpKeepsLostAbilities,
        &["708.11"],
        &["a-real-creature-without-abilities-gets-no-counters-as-it-is-turned-face-up"],
    ),
    (
        M::DevourQualityIsCreatures,
        &["702.82c"],
        &[
            "a-real-creature-that-devours-artifacts-takes-artifacts-and-no-creatures",
            "a-real-creature-devours-a-food-for-three-counters",
            "a-real-creature-devours-lands-and-looks-at-as-many-cards-as-its-power",
            "a-real-copy-of-a-creature-that-devours-artifacts-devours-artifacts",
            "a-real-token-that-devours-artifacts-asks-nothing-without-one",
        ],
    ),
    (
        M::FaceDownCastAsksForX,
        &["708.4"],
        &["a-real-x-creature-cast-face-down-asks-for-no-x"],
    ),
    (
        M::TurnedUpCopyReadsItsCard,
        &["708.10"],
        &[
            "a-real-face-down-copy-does-what-the-copied-creature-does-as-it-is-turned-face-up",
            "a-real-face-down-copy-forgets-what-its-own-card-does-as-it-is-turned-face-up",
        ],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::AfterFlip, "gx-core::act::entering::turn"),
    (M::ReadsOldFace, "gx-core::act::entering::turn"),
    (M::OnEnterTransformed, "gx-core::act::entering::own"),
    (M::ChoiceAsksProposer, "gx-core::control::replace::entry::turn"),
    (M::TransformOnly, "gx-core::act::entering::turn"),
    (M::TurnedUpSaysNothing, "gx-core::act::entering::turn"),
    (M::TurnedUpCountsItself, "gx-core::act::entering"),
    (M::TurnedUpKeepsLostAbilities, "gx-core::act::entering::turn"),
    (M::TurnedUpCopyReadsItsCard, "gx-core::act::entering::turn"),
    (M::FaceDownCastAsksForX, "gx-core::control::cast::facedown"),
    (M::DevourQualityIsCreatures, "gx-core::act::entering::picks"),
];
