//! The rows of a replacement of counters that would be put on something (CR
//! 122.6, 614.1a).
//!
//! The event is an `AddCounters` row: `a` the object, or 0 for a player's own
//! counters. The qualifier [`QUAL`] says the entry reads its routine argument
//! as a counter kind ([`kind`]) and a small number ([`number`]); the routine is
//! `ADD` or `MULTIPLY`, whose number may also be one of the words
//! [`MINUS_ONE`] and [`HALF`]. `gx-core::replace::put_counters` reads both.

/// The qualifier id of the rows (after `rebound::FROM_LIBRARY`).
pub const QUAL: u8 = 15;
/// The number of an `ADD` that takes one away (CR 107.1b).
pub const MINUS_ONE: u16 = 15;
/// The number of a `MULTIPLY` that halves, rounded down (CR 107.1a).
pub const HALF: u16 = 15;
/// The largest plain number an argument holds.
pub const MAX: u16 = 9;

/// The routine argument of counter kind `kind` (0 for every kind) and number `n`.
#[must_use]
pub const fn arg(kind: u8, n: u16) -> u16 {
    (kind as u16) << 4 | (n & 0xF)
}

/// The counter kind of a routine argument, 0 for every kind.
#[must_use]
pub const fn kind(arg: u16) -> u8 {
    (arg >> 4) as u8
}

/// The number of a routine argument.
#[must_use]
pub const fn number(arg: u16) -> u16 {
    arg & 0xF
}
