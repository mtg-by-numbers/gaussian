//! `gx-scenario::run::engine::mutant::eng_frames_a`: engine points for the
//! copies of Adventure and Prototype cards (CR 716.2b, 719.3c, 719.3d). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngFramesA;
    /// A copy of a spell on the stack takes face 0 of the card, not the face
    /// the original was cast as: a copy of an Adventure or a prototyped spell
    /// has the card's normal characteristics (CR 716.2b, 719.3c).
    CopySpellFaceDropped,
    /// A token copy of a permanent reads the card's face 0, not the face the
    /// permanent shows: a copy of a prototyped permanent is not prototyped
    /// (CR 719.3d).
    TokenCopyFaceDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopySpellFaceDropped, "copy-spell-face-dropped"),
    (M::TokenCopyFaceDropped, "token-copy-face-dropped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopySpellFaceDropped,
        &["716.2b", "719.3c", "721.3c", "723.3d"],
        &[
            "a-copy-of-an-adventure-spell-is-an-adventure",
            "a-copy-of-a-prototyped-spell-is-prototyped",
            "a-copy-of-an-omen-spell-is-an-omen",
            "a-copy-of-a-prepare-spell-is-a-prepare-spell",
        ],
    ),
    (
        M::TokenCopyFaceDropped,
        &["719.3d"],
        &["a-copy-of-a-prototyped-permanent-has-the-prototype-values"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopySpellFaceDropped, "gx-state::event::emit::copies"),
    (M::TokenCopyFaceDropped, "gx-core::exec::faces"),
];
