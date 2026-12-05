//! `gx-prog::spell::tally`: the this-turn tallies a trigger condition can name
//! (CR 603.2).
//!
//! The ids are those of the seat's `history` row, which `gx_state::event::tally`
//! owns and `GET_TALLY` reads. They are restated here because `gx-compile` has
//! no `gx-state` edge; renumbering the row in `gx-state` must renumber these
//! too (the scenarios under `scenarios/603/` fail otherwise).

/// Life gained this turn (CR 119.9): its points, so "the first time" compares
/// the tally with the gain's own amount.
pub const LIFE_GAINED: u16 = 0;
/// Cards drawn this turn (CR 121.2), one tally per card.
pub const DRAWS: u16 = 2;
/// Damage dealt to the seat as a player this turn, the amount summed
/// (CR 120.3a); every source, combat or not.
pub const DAMAGE_TAKEN: u16 = 6;
