//! Functional effect and cost bits for one activated ability (`rows/3`).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-encode`).

/// Effect draws cards (`Opcode::Draw`).
pub const DRAW: u16 = 1 << 0;
/// Mana ability or `Opcode::AddMana` / land ramp.
pub const RAMP: u16 = 1 << 1;
/// Effect destroys, exiles, or deals damage.
pub const REMOVAL: u16 = 1 << 2;
/// Effect creates a token.
pub const TOKEN: u16 = 1 << 3;
/// Effect adds `+1/+1` counters or grants an effect (`AddEffect`).
pub const BUFF: u16 = 1 << 4;
/// Effect recurs from graveyard.
pub const RECURSION: u16 = 1 << 5;
/// Cost includes `{T}` or tapping permanents.
pub const TAP_COST: u16 = 1 << 6;
/// Cost includes sacrificing the source or permanents.
pub const SAC_COST: u16 = 1 << 7;
/// Cost includes paying life.
pub const LIFE_COST: u16 = 1 << 8;
/// It targets (CR 115.1): what it does may depend on what it is aimed at.
pub const TARGET: u16 = 1 << 9;
/// Its mana cost has an `{X}` (CR 107.3a).
pub const X_COST: u16 = 1 << 10;
