//! `gx-view::trig_index::last`: the event and qualifier a counters row hears
//! (CR 603.2, 122.1a; `gx-compile::layout::counters` carries the same marker
//! values). A placement row hears `AddCounters` of +1/+1 or -1/-1; the
//! last-removal row (CR 702.63a) hears `RemoveCounters` of time counters, and
//! a removal row with a mode code any `RemoveCounters` of its kind (CR 122.6).

use super::counters;
use crate::sba_cand::counter;
use gx_state::event::EventKind;

/// The row marks a removal that leaves no time counter, not a placement.
pub const LAST: u8 = 0x80;

/// The bits of a removal row's mode code, low bit first: 0 is the last time
/// counter; `1 + 2 * kind + each` any removal of time, +1/+1, loyalty or (one
/// or more only) any kind (`gx-compile::layout::counters::removal_bits`).
const MODE: [u8; 3] = [0x04, 0x08, 0x20];

/// The mode code of a counters row's marker byte `this`, 0 for none (a put
/// row, the last-removal row, or no counters row).
#[inline]
pub fn mode(this: u8) -> u8 {
    if this & (LAST | counters::THIS) != LAST | counters::THIS {
        return 0;
    }
    MODE.iter()
        .enumerate()
        .fold(0, |c, (i, b)| c | u8::from(this & b != 0) << i)
}

/// Whether the removal row with marker byte `this` hears every counter
/// removed as an occurrence of its own (CR 603.2c).
#[inline]
pub fn each(this: u8) -> bool {
    let m = mode(this);
    m != 0 && m.is_multiple_of(2)
}

/// Whether the placement row with marker byte `this` hears every counter put
/// as an occurrence of its own (CR 603.2c).
#[inline]
pub fn put_each(this: u8) -> bool {
    let bits = counters::THIS | counters::EACH;
    this & (LAST | bits) == bits
}

/// The entry flags of the counters row with marker byte `this`: once each
/// turn (CR 603.2h), and a removal row's event group, its object, which "it"
/// reads (CR 603.2, 608.2h; the program's group mark is `LAST`'s bit).
pub(super) fn flags_of(this: u8) -> u8 {
    let once = if this & counters::ONCE != 0 {
        super::flags::ONCE_EACH_TURN
    } else {
        0
    };
    once | if mode(this) != 0 {
        super::flags::GROUP
    } else {
        0
    }
}

/// The event kind and counter id the counters row with marker byte `this` hears.
pub(super) fn hears(this: u8) -> (EventKind, u8) {
    if this & LAST != 0 {
        let id = match mode(this) {
            0..=2 => counter::TIME,
            3 | 4 => counter::PLUS_ONE,
            5 | 6 => counter::LOYALTY,
            _ => 0,
        };
        return (EventKind::RemoveCounters, id);
    }
    let id = if this & counters::MINUS != 0 {
        counter::MINUS_ONE
    } else {
        counter::PLUS_ONE
    };
    (EventKind::AddCounters, id)
}
