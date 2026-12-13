// group: DoorUnlock + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::door_unlock`: engine points for the
//! unlocked designations of a Room (CR 709.5c, 709.5d; docs/hld/16-scenarios.md).

group! {
    DoorUnlock;
    /// Unlocking a door writes no designation, so the Room shows no change (CR 709.5c).
    UnlockWritesNoDesignation,
    /// A Room whose half was cast enters with that door still locked (CR 709.5d).
    CastHalfEntersLocked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UnlockWritesNoDesignation, "unlock-writes-no-designation"),
    (M::CastHalfEntersLocked, "cast-half-enters-locked"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnlockWritesNoDesignation,
        &["709.5c"],
        &["an-unlocked-door-is-a-designation-the-room-shows"],
    ),
    (
        M::CastHalfEntersLocked,
        &["709.5d"],
        &["a-room-enters-with-the-door-of-the-half-cast-unlocked"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UnlockWritesNoDesignation, "gx-state::event::emit::faces"),
    (M::CastHalfEntersLocked, "gx-state::event::emit::faces"),
];
