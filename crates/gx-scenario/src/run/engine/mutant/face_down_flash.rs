// group: FaceDownFlash + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::face_down_flash`: the engine point for a face-down cast under a permission
//! to cast spells as though they had flash (`gx-core::control::cast::flash`; CR 601.3e, 708.4). It is a cold wrong
//! branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"), compiled in a debug
//! build only.

group! {
    FaceDownFlash;
    /// The permission is asked about the printed card, not the face-down spell (wrong, CR 601.3e).
    FaceDownFlashReadsPrinted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::FaceDownFlashReadsPrinted, "face-down-flash-reads-printed")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FaceDownFlashReadsPrinted,
    &["601.3e"],
    &[
        "a-real-flash-permission-for-green-creatures-does-not-cover-a-face-down-cast",
        "a-real-flash-permission-for-dragons-does-not-cover-a-dragon-cast-face-down",
        "a-real-flash-permission-for-colourless-spells-covers-a-green-card-cast-face-down",
        "a-real-flash-permission-for-creatures-covers-a-disguise-land-cast-face-down",
        "a-real-land-gives-flash-for-the-turn-to-a-disguise-land-cast-face-down",
        "a-real-top-card-is-cast-face-down-at-instant-speed-when-both-permissions-cover-it",
        "a-real-top-card-is-not-cast-face-down-with-flash-for-green-creatures",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::FaceDownFlashReadsPrinted, "gx-core::control::cast")];
