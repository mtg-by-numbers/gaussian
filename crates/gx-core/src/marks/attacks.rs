//! The value of a [`link::ATTACKS_TURN`] row, one for each creature declared as an attacker this
//! turn: how often it was, and which watches have counted it. Every reader and writer of the row
//! goes through [`of`] and [`Attacks::event`], so nothing takes the 16 bits for a number.

use super::{link, link_value};
use gx_prog::spell::tally::MAX_CHANGING_ATTACKS;
use gx_state::event::{EmitStore, Event, EventKind};

/// Bits 0 to 3 of the value hold the number of attacks.
const COUNT_BITS: u32 = 4;
const COUNT_MASK: u16 = (1 << COUNT_BITS) - 1;
const _: () = assert!(COUNT_BITS as usize + MAX_CHANGING_ATTACKS == u16::BITS as usize);

/// The attacks of one creature this turn (CR 508.1a). A creature that left the battlefield and
/// came back is a new object and has none (CR 400.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Attacks {
    /// How often it was declared as an attacker, stopping at 15.
    pub times: u16,
    /// The flags (`gx_prog::spell::tally::attack_flag`) of the watches that have counted it.
    pub counted: u16,
}

/// The attacks of `obj` this turn.
pub fn of<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Attacks {
    Attacks::unpack(link_value(g, obj, link::ATTACKS_TURN))
}

impl Attacks {
    /// The attacks after one more, which the watches `passed` count.
    pub fn again(self, passed: u16) -> Self {
        Self {
            times: (self.times + 1).min(COUNT_MASK),
            counted: self.counted | passed,
        }
    }

    /// The row's write for `obj`.
    pub fn event(self, obj: u32) -> Event {
        let value = self.times.min(COUNT_MASK) | self.counted << COUNT_BITS;
        Event::new(EventKind::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(link::ATTACKS_TURN) | u32::from(value) << 16)
    }

    /// The attacks the `LinkSet` row `ev` writes, `None` when it writes another mark.
    pub fn written(ev: &Event) -> Option<Self> {
        (ev.b & 0xFFFF == u32::from(link::ATTACKS_TURN)).then(|| Self::unpack((ev.b >> 16) as u16))
    }

    fn unpack(value: u16) -> Self {
        Self {
            times: value & COUNT_MASK,
            counted: value >> COUNT_BITS,
        }
    }
}
