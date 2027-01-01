// group: HiddenFaces + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::hidden_faces`: the engine points for the faces and halves a hidden card may be
//! played as (`gx-core::exec::hideaway`; CR 709.3a, 712.9, 716.3) and for who may look at a face-down one (CR 708.5). Each is a cold wrong branch behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug build only.

group! {
    HiddenFaces;
    /// A hidden card can be played as its first face or half only (wrong, CR 709.3a, 712.9, 716.3).
    HiddenCardFirstFaceOnly,
    /// "You may cast the exiled card" plays a land too (wrong, CR 305.9, 608.2g).
    HiddenCastPlaysALand,
    /// Every seat knows a card cast face down (wrong, CR 708.5).
    FaceDownCastKnownToAll,
    /// A new controller may not look at a face-down permanent (wrong, CR 708.5).
    FaceDownTakenUnseen,
    /// A copy of a face-down spell is the card itself (wrong, CR 707.2, 708.2).
    FaceDownSpellCopiedAsItsCard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HiddenCardFirstFaceOnly, "hidden-card-first-face-only"),
    (M::HiddenCastPlaysALand, "hidden-cast-plays-a-land"),
    (M::FaceDownCastKnownToAll, "face-down-cast-known-to-all"),
    (M::FaceDownTakenUnseen, "face-down-taken-unseen"),
    (M::FaceDownSpellCopiedAsItsCard, "face-down-spell-copied-as-its-card"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FaceDownCastKnownToAll,
        &["708.5"],
        &[
            "a-card-cast-face-down-is-known-to-its-caster-alone",
            "a-face-down-creature-that-leaves-is-shown-to-everyone",
            "a-hand-seen-before-a-face-down-cast-stays-seen",
            "a-new-controller-may-look-at-a-face-down-creature",
        ],
    ),
    (
        M::FaceDownSpellCopiedAsItsCard,
        &["708.5"],
        &["a-copy-of-a-face-down-spell-is-a-plain-two-two"],
    ),
    (
        M::FaceDownTakenUnseen,
        &["708.5"],
        &["a-new-controller-may-look-at-a-face-down-creature"],
    ),
    (
        M::HiddenCastPlaysALand,
        &["608.2d", "608.2g"],
        &[
            "a-real-hidden-land-is-not-played-where-the-card-says-cast",
            "a-real-hidden-two-faced-card-is-cast-only-where-the-card-says-cast",
        ],
    ),
    (
    M::HiddenCardFirstFaceOnly,
    &["608.2d"],
    &[
        "a-real-hidden-adventurer-card-is-cast-as-its-adventure",
        "a-real-hidden-split-card-asks-which-half-when-both-can-be-cast",
        "a-real-hidden-split-card-is-cast-as-its-second-half",
        "a-real-hidden-two-faced-card-is-played-as-the-land-behind-it",
    ],
),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HiddenCardFirstFaceOnly, "gx-core::exec::hideaway"),
    (M::HiddenCastPlaysALand, "gx-core::exec::hideaway"),
    (M::FaceDownCastKnownToAll, "gx-state::event::emit::moves"),
    (M::FaceDownTakenUnseen, "gx-core::control::follow"),
    (M::FaceDownSpellCopiedAsItsCard, "gx-state::event::emit::copies"),
];
