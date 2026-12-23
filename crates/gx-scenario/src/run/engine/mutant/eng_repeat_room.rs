// group: EngRepeatRoom + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_repeat_room`: the engine point for the room
//! the undo buffer keeps for the rest of a payment when a mana ability that nothing but
//! mana limits is repeated in it (CR 601.2g, 605.3a; #6666). Compiled in a debug build only.

group! {
    EngRepeatRoom;
    /// A payment window lists such an ability whatever room is left, so that repeating it
    /// fills the undo buffer and ends the game (wrong, CR 601.2g).
    WindowListsARepeatPastTheRoom,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::WindowListsARepeatPastTheRoom,
    "window-lists-a-repeat-past-the-room",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::WindowListsARepeatPastTheRoom,
    &["601.2g", "605.3a"],
    &["a-mana-ability-repeated-in-a-payment-leaves-room-to-pay"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::WindowListsARepeatPastTheRoom,
    "gx-core::control::activate::room",
)];
