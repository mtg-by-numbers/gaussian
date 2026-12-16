// group: EngTurnEntry + HOMES + SCOPED + POINTS
//! Engine points for transform-time modifiers on `SetFace` (CR 701.27i, 701.28a).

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
}

pub const POINTS: &[(M, &str)] = &[
    (M::AfterFlip, "turn-entry-after-flip"),
    (M::ReadsOldFace, "turn-entry-reads-old-face"),
    (M::OnEnterTransformed, "turn-entry-on-enter-transformed"),
    (M::ChoiceAsksProposer, "turn-choice-asks-proposer"),
    (M::TransformOnly, "turn-entry-transform-only"),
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
];

pub const HOMES: &[(M, &str)] = &[
    (M::AfterFlip, "gx-core::act::entering::turn"),
    (M::ReadsOldFace, "gx-core::act::entering::turn"),
    (M::OnEnterTransformed, "gx-core::act::entering::own"),
    (M::ChoiceAsksProposer, "gx-core::control::replace::entry::turn"),
    (M::TransformOnly, "gx-core::act::entering::turn"),
];
