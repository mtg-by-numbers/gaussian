//! `gx-prog::spell::impulse_bits`: where the fields of an exile-and-play
//! permission sit in its two packed words, once (CR 611.2a, 400.7; #4402).
//!
//! The compiler, the link step (`gx-bench`) and the engine read these, never a
//! literal shift; the `const` assertions below fail the build when two fields of
//! one word share a bit. Window operand: choose one 0, until 1-2, cast only 3,
//! any type 4, controller plays 5, any colour 6, face down 7, watch plus one
//! 8-12, result register plus one 13-15. Held value: seat 0-2, cast only 3, any type 4, any colour 5, watch plus
//! one 6-10 (0 is no watch), pay {2} 11.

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
    /// `v` placed in the field (excess bits dropped).
    pub const fn put(self, v: u16) -> u16 {
        (v << self.shift) & self.mask()
    }
}

const fn f(shift: u8, width: u8) -> Field {
    Field { shift, width }
}

/// The `IMPULSE_EXILE` window operand (its third argument).
pub mod window {
    use super::{Field, f};
    /// "Choose one": only the cards of `s0` get the permission (not held).
    pub const CHOOSE: Field = f(0, 1);
    /// 0 this turn, 1 next turn, 2 next end step, 3 while exiled.
    pub const UNTIL: Field = f(1, 2);
    /// Cast only, never a land play.
    pub const CAST_ONLY: Field = f(3, 1);
    /// Mana of any type.
    pub const ANY_TYPE: Field = f(4, 1);
    /// The controller plays, not the library's owner.
    pub const CONTROLLER: Field = f(5, 1);
    /// Mana of any colour, not {C}.
    pub const ANY_COLOUR: Field = f(6, 1);
    /// Exiled face down, looked at by the player alone.
    pub const FACE_DOWN: Field = f(7, 1);
    /// The watch plus one the permission is conditional on, 0 none.
    pub const WATCH: Field = f(8, 5);
    /// The set register plus one that holds the cards the exile took, for a later instruction
    /// that reads them (CR 608.2c, 603.7c); 0 none.
    pub const RESULT: Field = f(13, 3);
    /// Every field.
    pub const ALL: [Field; 9] = [
        CHOOSE, UNTIL, CAST_ONLY, ANY_TYPE, CONTROLLER, ANY_COLOUR, FACE_DOWN, WATCH, RESULT,
    ];
}

/// The held mark's value (`exile_permit::held_value`).
pub mod held {
    use super::{Field, f};
    /// The seat that may play the card.
    pub const SEAT: Field = f(0, 3);
    /// Cast only.
    pub const CAST_ONLY: Field = f(3, 1);
    /// Mana of any type.
    pub const ANY_TYPE: Field = f(4, 1);
    /// Mana of any colour.
    pub const ANY_COLOUR: Field = f(5, 1);
    /// The watch plus one the permission is conditional on, 0 none.
    pub const WATCH: Field = f(6, 5);
    /// The cast pays {2} rather than the card's mana cost (airbend, CR 701.65a).
    pub const PAY_TWO: Field = f(11, 1);
    /// Every field.
    pub const ALL: [Field; 6] = [SEAT, CAST_ONLY, ANY_TYPE, ANY_COLOUR, WATCH, PAY_TWO];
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

/// One past the highest window bit: a window at or past `1 << WINDOW_END` is unknown.
pub const WINDOW_END: u8 = window::RESULT.shift + window::RESULT.width;

// Backstop: no two fields of one word overlap, and a watch plus one fits.
const _: () = assert!(!overlap(&window::ALL), "window operand fields overlap");
const _: () = assert!(!overlap(&held::ALL), "held value fields overlap");
const _: () = assert!(super::tally::MAX_WATCHES < 1 << window::WATCH.width);
const _: () = assert!(super::tally::MAX_WATCHES < 1 << held::WATCH.width);

#[cfg(test)]
mod tests {
    use super::*;

    /// The positions are part of the compiled programs: a move is a format change.
    #[test]
    fn the_fields_sit_where_programs_put_them() {
        assert_eq!(window::UNTIL.mask(), 0b110);
        assert_eq!(window::CAST_ONLY.mask(), 1 << 3);
        assert_eq!(window::ANY_TYPE.mask(), 1 << 4);
        assert_eq!(window::CONTROLLER.mask(), 1 << 5);
        assert_eq!(window::ANY_COLOUR.mask(), 1 << 6);
        assert_eq!(window::FACE_DOWN.mask(), 1 << 7);
        assert_eq!(window::WATCH.mask(), 0b1_1111 << 8);
        assert_eq!((held::SEAT.mask(), held::ANY_COLOUR.mask()), (7, 1 << 5));
        assert_eq!(held::WATCH.mask(), 0b1_1111 << 6);
        assert_eq!(window::RESULT.mask(), 0b111 << 13);
        assert_eq!(WINDOW_END, 16);
    }

    #[test]
    fn overlap_sees_a_shared_bit_and_a_field_past_the_word() {
        assert!(overlap(&[f(0, 3), f(2, 1)]));
        assert!(overlap(&[f(15, 2)]));
        assert!(!overlap(&[f(0, 3), f(3, 1)]));
    }
}
