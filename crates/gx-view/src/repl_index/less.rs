//! The routine arguments of a replacement that makes less of an event (CR 107.1a,
//! 614.1a). A damage row's `ADD` or `MULTIPLY` whose argument has the bit [`LESS`]
//! takes its number away or divides by it, rounded down; a `GAIN_INSTEAD` with
//! [`LOSE_THAT_MUCH`] makes a gain of life a loss of the event's amount.

use super::routine;

/// The bit of an argument whose number is taken away or divided by.
pub const LESS: u16 = 0x100;
/// The argument of a gain of life that becomes a loss of that much.
pub const LOSE_THAT_MUCH: u16 = 0xFFF;

/// What a damage row's routine `id` leaves of `n`; `None` when `id` is no such
/// routine.
#[must_use]
pub const fn left(id: u16, n: u32) -> Option<u32> {
    let arg = routine::arg(id);
    if arg & LESS == 0 {
        return None;
    }
    let by = (arg & 0xFF) as u32;
    match routine::form(id) {
        routine::ADD => Some(n.saturating_sub(by)),
        routine::MULTIPLY => n.checked_div(by),
        _ => None,
    }
}
