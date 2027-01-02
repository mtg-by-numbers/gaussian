//! `gx-scenario::run::engine::mutant::eng_transform`: engine points for the
//! "transformed permanent" status (CR 701.27h). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngTransform;
    /// A double-faced permanent with its front face up reads as a transformed permanent, so one that is
    /// turned back still does (CR 701.27h).
    TransformedStatusSticks,
    /// No token with its back face up is a transformed permanent (CR 707.8a).
    TokenBackFaceIsNot,
    /// A token copy of a double-faced copy has the faces of the card that was copied (CR 707.8a, 608.2h).
    DepartedTokenFacesForgotten,
    /// No modal double-faced permanent with its back face up is one (CR 701.27h, 712.1).
    ModalBackFaceIsNot,
    /// A melded permanent is one (CR 701.27h).
    MeldedIs,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TransformedStatusSticks, "transformed-status-sticks"),
    (M::TokenBackFaceIsNot, "token-back-face-is-not-transformed"),
    (M::DepartedTokenFacesForgotten, "departed-token-faces-forgotten"),
    (M::ModalBackFaceIsNot, "modal-back-face-is-not-transformed"),
    (M::MeldedIs, "melded-permanent-is-transformed"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const FRONT_AGAIN: &str = "a-permanent-turned-back-to-its-front-face-is-not-transformed";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
#[rustfmt::skip]
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TransformedStatusSticks, &["701.27h"], &[FRONT_AGAIN]),
    (M::TokenBackFaceIsNot, &["701.27h"], &["a-real-token-copy-of-a-turned-permanent-is-transformed-until-it-turns"]),
    (M::DepartedTokenFacesForgotten, &["608.2h"], &[
        "a-real-token-copy-of-a-double-faced-token-that-left-as-a-copy-transforms",
        "a-real-token-copy-of-a-double-faced-token-that-left-as-a-copy-keeps-the-copied-face",
        "a-real-token-copy-of-a-one-faced-token-that-left-as-a-copy-has-one-face",
        "a-real-token-copy-of-a-card-that-left-as-a-copy-of-its-like-keeps-the-copied-face",
    ]),
    (M::ModalBackFaceIsNot, &["701.27h"], &["a-real-count-of-transformed-permanents-has-a-land-played-by-its-back-face", "a-real-creature-has-its-ability-by-a-land-played-by-its-back-face", "a-real-land-played-by-its-back-face-enters-transformed"]),
    (M::MeldedIs, &["701.27h"], &["a-real-melded-permanent-is-never-transformed"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TransformedStatusSticks, "gx-view::chars"),
    (M::TokenBackFaceIsNot, "gx-view::chars"),
    (M::DepartedTokenFacesForgotten, "gx-core::exec::faces::mark"),
    (M::ModalBackFaceIsNot, "gx-view::chars"),
    (M::MeldedIs, "gx-view::chars"),
];
