// group: FaceDownHeld + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::face_down_held`: the wrong branch of the op
//! that exiles a card face down for one player to look at and play (CR 406.3):
//! it lets the card's owner look. Compiled in a debug build only.

group! {
    FaceDownHeld;
    /// The player who exiled the card face down may look at it (CR 406.3).
    FaceDownExileShownToItsOwner,
}

/// The `gx_state::mutant::on` name the engine point turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::FaceDownExileShownToItsOwner,
    "face-down-exile-shown-to-its-owner",
)];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FaceDownExileShownToItsOwner,
    &["406.3"],
    &["a-card-exiled-face-down-is-shown-to-the-player-who-may-play-it-alone"],
)];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[(M::FaceDownExileShownToItsOwner, "gx-core::exec::m1p_impulse")];
