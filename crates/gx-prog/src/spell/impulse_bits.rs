//! `gx-prog::spell::impulse_bits`: where the fields of the `IMPULSE_EXILE` window operand sit,
//! once (CR 611.2a).
//!
//! The compiler and the engine read these, never a literal shift; the `const` assertion below fails
//! the build when two fields share a bit. How long the permission lasts and what it costs is a row
//! of the program ([`Permit`](crate::side::Permit)), which the operand names.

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
    /// "Choose one": only the cards of `s0` get the permission.
    pub const CHOOSE: Field = f(0, 1);
    /// The controller plays, not the library's owner.
    pub const CONTROLLER: Field = f(1, 1);
    /// Exiled face down, looked at by the player alone.
    pub const FACE_DOWN: Field = f(2, 1);
    /// The set register plus one that holds the cards the exile took, for a later instruction
    /// that reads them (CR 608.2c, 603.7c); 0 none.
    pub const RESULT: Field = f(3, 3);
    /// Which permission of the routine the cards get (`Program::permit_made`; CR 601.3, 611.2a).
    pub const PERMIT: Field = f(6, 8);
    /// Every field.
    pub const ALL: [Field; 5] = [CHOOSE, CONTROLLER, FACE_DOWN, RESULT, PERMIT];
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
pub const WINDOW_END: u8 = window::PERMIT.shift + window::PERMIT.width;

// Backstop: no two fields overlap.
const _: () = assert!(!overlap(&window::ALL), "window operand fields overlap");

#[cfg(test)]
mod tests {
    use super::*;

    /// The positions are part of the compiled programs: a move is a format change.
    #[test]
    fn the_fields_sit_where_programs_put_them() {
        let masks = window::ALL.map(Field::mask);
        assert_eq!(masks, [1, 1 << 1, 1 << 2, 0b111 << 3, 0xFF << 6]);
        assert_eq!(WINDOW_END, 14);
    }

    #[test]
    fn overlap_sees_a_shared_bit_and_a_field_past_the_word() {
        assert!(overlap(&[f(0, 3), f(2, 1)]));
        assert!(overlap(&[f(15, 2)]));
        assert!(!overlap(&[f(0, 3), f(3, 1)]));
    }
}
