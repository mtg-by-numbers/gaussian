// group: DredgeCompile + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::dredge_compile`: the wrong compiles of
//! printed dredge (CR 702.52a, 702.52b), branches in `gx-compile` behind
//! `toggle::on("name")` ([`toggle`] names them).

group! {
    DredgeCompile;
    /// A card with dredge compiles no draw replacement, so a draw never offers
    /// it (wrong, CR 702.52a).
    DredgeNotCompiled,
    /// Dredge N is compiled as dredge N + 1: one card more is needed in the
    /// library and one more is milled (wrong, CR 702.52a, 702.52b).
    DredgeCountOneOver,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DredgeNotCompiled,
        &["702.52a"],
        &[
            "a-real-dredge-creature-is-offered-on-the-draw-step-and-mills-three",
            "a-real-dredge-land-is-offered-from-the-graveyard",
        ],
    ),
    (
        M::DredgeCountOneOver,
        &["702.52a", "702.52b"],
        &[
            "a-real-dredge-one-card-is-offered-with-exactly-one-card-in-the-library",
            "a-real-dredge-creature-is-offered-on-the-draw-step-and-mills-three",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DredgeNotCompiled, "gx-compile::mech::dredge"),
    (M::DredgeCountOneOver, "gx-compile::mech::dredge"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DredgeNotCompiled => "dredge-not-compiled",
        M::DredgeCountOneOver => "dredge-count-one-over",
    }
}
