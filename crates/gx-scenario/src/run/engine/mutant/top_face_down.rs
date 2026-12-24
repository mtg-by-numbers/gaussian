// group: TopFaceDown + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::top_face_down`: the engine points for the face-down cast of the library's top
//! card under a permission to cast from there (`gx-core::control::cast::origin::top_permit::down`; CR 708.4, 601.3e).
//! Each is a cold wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"),
//! compiled in a debug build only.

group! {
    TopFaceDown;
    /// The top card is offered its printed cast only (wrong, CR 708.4).
    TopFaceDownUnoffered,
    /// The permission is asked about the printed face, not the face-down spell (wrong, CR 601.3e).
    TopFaceDownReadsPrinted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TopFaceDownUnoffered, "top-permit-face-down-unoffered"),
    (M::TopFaceDownReadsPrinted, "top-permit-face-down-reads-printed"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TopFaceDownUnoffered,
        &["708.4"],
        &["a-real-top-card-is-cast-face-down-by-a-creature-spell-permission"],
    ),
    (
        M::TopFaceDownReadsPrinted,
        &["601.3e"],
        &[
            "a-real-creature-spell-permission-casts-a-disguise-land-from-the-top-face-down",
            "a-real-colourless-spell-permission-casts-a-green-card-from-the-top-only-face-down",
            "a-real-dragon-spell-permission-does-not-cast-a-dragon-from-the-top-face-down",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TopFaceDownUnoffered, "gx-core::control::cast"),
    (M::TopFaceDownReadsPrinted, "gx-core::control::cast"),
];
