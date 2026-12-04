//! `gx-prog::flex_leg`: a hybrid or Phyrexian symbol of an activated cost
//! as a [`crate::spell::leg::FLEX_PIP`] leg's `n` (CR 107.4e, 107.4f, 602.2b).

use crate::spell::{FlexKind, FlexPip};

impl FlexPip {
    /// The symbol as a [`crate::spell::leg::FLEX_PIP`] leg's `n`: the kind (declaration
    /// order) in bits 8 to 9, `a` in bits 4 to 7, `b` in bits 0 to 3.
    pub const fn pack(self) -> u16 {
        (self.kind as u16) << 8 | ((self.a & 15) as u16) << 4 | (self.b & 15) as u16
    }

    /// The symbol a [`crate::spell::leg::FLEX_PIP`] leg's `n` carries ([`Self::pack`]).
    pub const fn unpack(n: u16) -> Self {
        let kind = match (n >> 8) & 3 {
            0 => FlexKind::Hybrid,
            1 => FlexKind::TwoGeneric,
            2 => FlexKind::Phyrexian,
            _ => FlexKind::HybridPhyrexian,
        };
        Self {
            kind,
            a: ((n >> 4) & 15) as u8,
            b: (n & 15) as u8,
        }
    }
}
