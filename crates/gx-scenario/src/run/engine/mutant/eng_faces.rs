//! `gx-scenario::run::engine::mutant::eng_faces`: engine points for the face
//! question of a cast made by a resolving effect (CR 608.2g, 709.3, 712.8b,
//! 716.3), the breaks #2165 checked by hand, and for a bestowed Aura ceasing
//! to be bestowed (CR 702.103e, 702.103f). A variant is a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only. To add one: a variant,
//! a `POINTS` row (the point's name), a `SCOPED` row (CR ids, the scenario
//! stems that must fail on it), a `HOMES` row and the `on(..)` call site.

group! {
    EngFaces;
    /// `face_pick` casts face 0 in mode 0 whatever the options and the
    /// pick: the engine before faces were asked (CR 608.2g, 709.3).
    FacePickAlwaysFaceZero,
    /// `face_castable` tests the mana value cap against face 0's cost, not
    /// the face being cast (CR 709.3a, 601.3e).
    FaceCapOnFaceZero,
    /// `face_pick` ignores the controller's pick in register 7 and takes the
    /// first castable option (CR 709.3, 712.8b, 716.3).
    FacePickIgnoresChoice,
    /// `ask_face` keeps every option of the mask without testing that its
    /// targets can be chosen (CR 709.3a, 601.2c).
    AskFaceSkipsTargetTest,
    /// A fused spell's right half looks its effect parts up by the left
    /// half's routine, so it makes the left half's effect (CR 702.102d).
    FusedHalfPartsOfLeftHalf,
    /// A divided spell's later target list still offers the targets chosen
    /// before it: one instance of "target" may repeat an object (CR 115.3, 601.2c).
    DividedTargetsMayRepeat,
    /// A divided spell's castability does not count distinct targets: one
    /// legal creature serves every target (CR 115.3, 601.2c).
    DividedCastabilityCountsRepeats,
    /// A bestowed Aura spell with an illegal target is removed as any Aura
    /// spell, not resolved as a creature spell (wrong, CR 702.103e).
    BestowIllegalTargetRemoved,
    /// A bestowed Aura that becomes unattached goes to its owner's graveyard
    /// as any Aura (704.5m), not ceasing to be bestowed (wrong, CR 702.103f).
    BestowedAuraToGraveyard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FacePickAlwaysFaceZero, "face-pick-always-face-zero"),
    (M::FaceCapOnFaceZero, "face-cap-on-face-zero"),
    (M::FacePickIgnoresChoice, "face-pick-ignores-choice"),
    (M::AskFaceSkipsTargetTest, "ask-face-skips-target-test"),
    (
        M::FusedHalfPartsOfLeftHalf,
        "fused-half-parts-of-left-half",
    ),
    (M::DividedTargetsMayRepeat, "divided-targets-may-repeat"),
    (
        M::DividedCastabilityCountsRepeats,
        "divided-castability-counts-repeats",
    ),
    (M::BestowIllegalTargetRemoved, "bestow-illegal-target-removed"),
    (M::BestowedAuraToGraveyard, "bestowed-aura-to-graveyard"),
];

/// No engine point is rule-wide: each is claim-scoped to the scenarios that
/// prove the face question it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FacePickAlwaysFaceZero,
        &["608.2g", "709.3", "709.3a", "712.8b", "716.3", "702.102a"],
        &[
            "a-half-with-no-legal-target-is-not-offered-to-a-resolving-cast",
            "a-mana-value-cap-is-tested-against-the-half-being-cast",
            "a-modal-card-cast-by-a-resolving-effect-may-be-cast-as-its-back-face",
            "a-split-card-cast-by-a-resolving-effect-is-cast-as-the-half-its-controller-picks",
            "an-adventurer-card-cast-by-a-resolving-effect-may-be-cast-as-its-adventure",
            "fuse-a-split-card-cast-from-a-hand-by-a-resolving-effect-may-be-fused",
        ],
    ),
    (
        M::FaceCapOnFaceZero,
        &["709.3a", "601.3e"],
        &["a-mana-value-cap-is-tested-against-the-half-being-cast"],
    ),
    (
        M::FacePickIgnoresChoice,
        &["709.3", "712.8b", "716.3", "702.102a"],
        &[
            "a-modal-card-cast-by-a-resolving-effect-may-be-cast-as-its-back-face",
            "a-split-card-cast-by-a-resolving-effect-is-cast-as-the-half-its-controller-picks",
            "an-adventurer-card-cast-by-a-resolving-effect-may-be-cast-as-its-adventure",
            "fuse-a-split-card-cast-from-a-hand-by-a-resolving-effect-may-be-fused",
        ],
    ),
    (
        M::AskFaceSkipsTargetTest,
        &["709.3a"],
        &["a-half-with-no-legal-target-is-not-offered-to-a-resolving-cast"],
    ),
    (
        M::FusedHalfPartsOfLeftHalf,
        &["702.102d"],
        &["fuse-each-half-of-a-fused-spell-makes-its-own-continuous-effect"],
    ),
    (
        M::DividedTargetsMayRepeat,
        &["601.2c", "115.3"],
        &["a-divided-spells-targets-are-distinct"],
    ),
    (
        M::DividedCastabilityCountsRepeats,
        &["601.2c", "115.3"],
        &["a-divided-spell-needs-as-many-distinct-targets-as-it-has"],
    ),
    (
        M::BestowIllegalTargetRemoved,
        &["702.103e"],
        &["a-real-bestowed-spell-whose-target-is-gone-resolves-as-a-creature"],
    ),
    (
        M::BestowedAuraToGraveyard,
        &["702.103f", "702.103g"],
        &[
            "a-real-bestowed-aura-whose-creature-dies-becomes-a-creature",
            "a-real-bestowed-aura-on-an-illegal-creature-becomes-an-unattached-creature",
            "a-real-phased-in-unattached-bestowed-aura-becomes-a-creature",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FacePickAlwaysFaceZero, "gx-core::exec::sets::cast"),
    (M::FaceCapOnFaceZero, "gx-core::exec::sets::cast"),
    (M::FacePickIgnoresChoice, "gx-core::exec::sets::cast"),
    (
        M::AskFaceSkipsTargetTest,
        "gx-core::control::resolve::begin_cast",
    ),
    (M::FusedHalfPartsOfLeftHalf, "gx-core::control::resolve::fused"),
    (
        M::DividedTargetsMayRepeat,
        "gx-core::control::cast::candidates::feasible::joint",
    ),
    (
        M::DividedCastabilityCountsRepeats,
        "gx-core::control::cast::candidates::feasible::joint",
    ),
    (
        M::BestowIllegalTargetRemoved,
        "gx-core::control::resolve::bestow",
    ),
    (M::BestowedAuraToGraveyard, "gx-core::control::sba::bestow"),
];
