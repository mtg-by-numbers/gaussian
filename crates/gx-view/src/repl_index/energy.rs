//! The qualifier row of a replacement of getting energy (CR 107.14, 122.1,
//! 614.1a): "if you would get one or more {E}".
//!
//! Energy is a seat counter, so the event is an `AddCounters` row with no
//! object (`a` is 0) whose counter id is the energy id; the row's amount is
//! the number of counters. The qualifier names that row, so a replacement of
//! the energy a player gets hears neither another seat counter (poison, rad)
//! nor an object's counter. `gx-core::replace::qual` reads the event.

/// The qualifier id of the energy row (after the coin and die rows).
pub const QUAL: u8 = 12;
