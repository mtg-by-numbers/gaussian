//! `gx-core::control::cast::origin::spend`: how mana is spent on a cast, "as though it were mana of any
//! type" or "of any colour" (CR 609.4b). The payment is told by its `admit` ([`any`]); the cost stays.

use crate::mana::any;

/// How mana may be spent on a cast; the larger covers the smaller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Spend {
    No,
    Colour,
    Type,
}

impl Spend {
    /// What a frame's byte says ([`super::super::total::lock`]); a later one is no way.
    pub(crate) const fn read(byte: u8) -> Self {
        match byte {
            1 => Self::Colour,
            2 => Self::Type,
            _ => Self::No,
        }
    }

    pub(crate) const fn of(any_type: bool, any_colour: bool) -> Self {
        match (any_type, any_colour) {
            (true, _) => Self::Type,
            (_, true) => Self::Colour,
            _ => Self::No,
        }
    }

    pub(crate) fn any(self) -> bool {
        self != Self::No
    }

    /// What the `admit` of a payment says of mana that is spent so ([`crate::mana::any`]).
    pub(crate) fn admit(self) -> u128 {
        // Engine points (CR 609.4b, 107.4c): wrong, mana is spent as what it is; any colour is any type.
        if gx_state::mutant::on("permit-any-mana-ignored") {
            return 0;
        }
        match self {
            Self::No => 0,
            Self::Colour if !gx_state::mutant::on("any-colour-pays-colourless") => any::COLOUR,
            _ => any::TYPE,
        }
    }
}
