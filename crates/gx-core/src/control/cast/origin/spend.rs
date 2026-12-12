//! `gx-core::control::cast::origin::spend`: how mana spent "as though it were
//! mana of any type" or "of any colour" prices a cast (CR 609.4b): any type
//! makes the coloured pips and {C} generic, any colour the coloured pips only
//! ({C} is no colour, CR 107.4c). Snow pips stay.

/// How mana may be spent on a cast; the larger covers the smaller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Spend {
    No,
    Colour,
    Type,
}

impl Spend {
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

    /// Whether pip `i` (W U B R G C, snow, generic) is made generic; the wrong
    /// engine `any-colour-pays-colourless` treats both kinds alike.
    pub(crate) fn reaches(self, i: usize) -> bool {
        match self {
            Self::No => false,
            Self::Colour if !gx_state::mutant::on("any-colour-pays-colourless") => i < 5,
            _ => i < gx_prog::spell::SNOW,
        }
    }
}
