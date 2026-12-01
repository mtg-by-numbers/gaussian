//! `gx-prog::casting`: a face's ways to cast it (CR 601.2b, 118.9, 702.34a), as the engine reads them
//! (`gx_view::ce::part::Program::casting`).
//!
//! One [`Casting`] is one permission of the face: flashback (CR 702.34a),
//! the card may be cast from its owner's graveyard for [`Casting::pips`], or
//! for its own mana cost with [`flag::PRINTED`], and is exiled when it
//! leaves the stack.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md#algorithms); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::spell::Pips;

/// Bits of [`Casting::flags`].
pub mod flag {
    /// CR 702.34a: it may be cast from its owner's graveyard, and is exiled
    /// when it leaves the stack.
    pub const FLASHBACK: u8 = 1;
    /// The cost of the permission is the card's own mana cost.
    pub const PRINTED: u8 = 2;
    /// "This spell costs {N} less to cast" (CR 601.2f, 118.7): [`super::Casting::pips`]
    /// is the reduction; applies to the spell cast from any zone.
    pub const REDUCE: u8 = 4;
    /// A required additional cost of mana (CR 601.2b): [`super::Casting::pips`]
    /// is added to the total.
    pub const ADDITIONAL: u8 = 8;
}

/// Most casting records one face has.
pub const MAX_PER_FACE: usize = 3;

/// One casting record of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Casting {
    /// [`flag`] bits; 0 for none.
    pub flags: u8,
    /// The cost of the permission, in [`Pips`] order (W, U, B, R, G, C,
    /// `{S}`, generic), unless [`flag::PRINTED`].
    pub pips: Pips,
}

impl Casting {
    /// A record that changes nothing.
    pub const NONE: Casting = Casting {
        flags: 0,
        pips: [0; 8],
    };

    /// Whether this record is a flashback permission (CR 702.34a).
    pub const fn flashback(&self) -> bool {
        self.flags & flag::FLASHBACK != 0
    }

    /// Whether this record is a reduction of the spell's own cost.
    pub const fn reduces(&self) -> bool {
        self.flags & flag::REDUCE != 0
    }

    /// The cost this record names for a card whose mana cost is `printed`
    /// (CR 118.9: it replaces the mana cost).
    pub const fn cost(&self, printed: Pips) -> Pips {
        if self.flags & flag::PRINTED != 0 {
            printed
        } else {
            self.pips
        }
    }
}
