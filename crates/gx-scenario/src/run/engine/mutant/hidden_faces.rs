// group: HiddenFaces + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::hidden_faces`: the engine points for the faces and halves a hidden card may be
//! played as (`gx-core::exec::hideaway`; CR 709.3a, 712.9, 716.3). Each is a cold wrong branch behind
//! `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug build only.

group! {
    HiddenFaces;
    /// A hidden card can be played as its first face or half only (wrong, CR 709.3a, 712.9, 716.3).
    HiddenCardFirstFaceOnly,
    /// "You may cast the exiled card" plays a land too (wrong, CR 305.9, 608.2g).
    HiddenCastPlaysALand,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HiddenCardFirstFaceOnly, "hidden-card-first-face-only"),
    (M::HiddenCastPlaysALand, "hidden-cast-plays-a-land"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
];
