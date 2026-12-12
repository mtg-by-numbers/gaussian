//! `gx-prog::spell::impulse_bits`: where the fields of an exile-and-play
//! permission sit in its two packed words, in one place (CR 611.2a, 400.7;
//! #4402).
//!
//! Three branches took the same free bits of the `IMPULSE_EXILE` window operand
//! and of the held mark's value; so the layout lives here, and the compiler
//! (`gx-compile`), the link step (`gx-bench`) and the engine (`gx-core`) read
//! these constants, never a literal shift. A compile-time assertion
//! ([`overlap`]) fails the build when two fields of one word share a bit.
//!
//! | window operand | bits |
//! |---|---|
//! | choose one (never set) | 0 |
//! | `until` | 1 to 2 |
//! | cast only | 3 |
//! | mana of any type | 4 |
//! | the controller plays | 5 |
//! | mana of any colour | 6 |
//! | face down | 7 |
//! | watch plus one (0 none) | 8 to 12 |
//!
//! | held value | bits |
//! |---|---|
//! | seat | 0 to 2 |
//! | cast only | 3 |
//! | mana of any type | 4 |
//! | mana of any colour | 5 |
//! | watch plus one (0 none) | 6 to 10 |
//!
//! A watch field holds `1..=MAX_WATCHES` ([`super::tally::MAX_WATCHES`] is 24, so
//! five bits always fit; asserted below).

/// One field of a packed word: its lowest bit and its width in bits.
#[derive(Clone, Copy)]
pub struct Field {
    /// The lowest bit.
    pub shift: u8,
    /// The number of bits.
    pub width: u8,
}

impl Field {
    /// The field's bits, in place.
    pub const fn mask(self) -> u16 {
        (((1u32 << self.width) - 1) << self.shift) as u16
    }
    /// The field's value in word `w`.
    pub const fn get(self, w: u16) -> u16 {
        (w & self.mask()) >> self.shift
    }
    /// `v` placed in the field (its excess bits dropped).
    pub const fn put(self, v: u16) -> u16 {
        (v << self.shift) & self.mask()
    }
}

const fn bit(shift: u8) -> Field {
    Field { shift, width: 1 }
}

/// The `IMPULSE_EXILE` window operand (its third argument).
pub mod window {
    use super::{Field, bit};
    /// "Choose one": never set, the op fails on it.
    pub const CHOOSE: Field = bit(0);
    /// The window: 0 this turn, 1 next turn, 2 next end step, 3 while exiled.
    pub const UNTIL: Field = Field { shift: 1, width: 2 };
    /// Cast only, never a land play.
    pub const CAST_ONLY: Field = bit(3);
    /// Mana of any type.
    pub const ANY_TYPE: Field = bit(4);
    /// The controller plays, not the library's owner.
    pub const CONTROLLER: Field = bit(5);
    /// Mana of any colour, not {C}.
    pub const ANY_COLOUR: Field = bit(6);
    /// Exiled face down, looked at by the player alone.
    pub const FACE_DOWN: Field = bit(7);
    /// The program's watch plus one the permission is conditional on, 0 none.
    pub const WATCH: Field = Field { shift: 8, width: 5 };
    /// Every field, for [`overlap`](super::overlap).
    pub const ALL: [Field; 8] = [
        CHOOSE, UNTIL, CAST_ONLY, ANY_TYPE, CONTROLLER, ANY_COLOUR, FACE_DOWN, WATCH,
    ];
}

/// The held mark's value (`exile_permit::held_value`).
pub mod held {
    use super::{Field, bit};
    /// The seat that may play the card.
    pub const SEAT: Field = Field { shift: 0, width: 3 };
    /// Cast only.
    pub const CAST_ONLY: Field = bit(3);
    /// Mana of any type.
    pub const ANY_TYPE: Field = bit(4);
    /// Mana of any colour.
    pub const ANY_COLOUR: Field = bit(5);
    /// The watch plus one the permission is conditional on, 0 none.
    pub const WATCH: Field = Field { shift: 6, width: 5 };
    /// Every field, for [`overlap`](super::overlap).
    pub const ALL: [Field; 5] = [SEAT, CAST_ONLY, ANY_TYPE, ANY_COLOUR, WATCH];
}

/// Whether two fields of `all` share a bit, or one leaves its 16-bit word.
pub const fn overlap(all: &[Field]) -> bool {
    let mut seen = 0u32;
    let mut rest = all;
    while let [f, tail @ ..] = rest {
        let m = ((1u32 << f.width) - 1) << f.shift;
        if seen & m != 0 || m > 0xFFFF {
            return true;
        }
        seen |= m;
        rest = tail;
    }
    false
}

/// The highest bit any field of the window operand uses, plus one: a window
/// at or past `1 << WINDOW_END` is unknown.
pub const WINDOW_END: u8 = window::WATCH.shift + window::WATCH.width;

// Backstop: no two fields of one word overlap, and a watch plus one fits.
const _: () = assert!(!overlap(&window::ALL), "window operand fields overlap");
const _: () = assert!(!overlap(&held::ALL), "held value fields overlap");
const _: () = assert!(super::tally::MAX_WATCHES < 1 << window::WATCH.width);
const _: () = assert!(super::tally::MAX_WATCHES < 1 << held::WATCH.width);
