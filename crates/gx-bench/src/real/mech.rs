//! `gx-bench::real::mech`: the keyword-mechanic face bytes and program
//! facts the real-card program serves (02 "Keyword mechanics from card
//! text"): each face's attachment kind, enchant restriction, protection
//! colours and landwalk types from its compiled row (`Row::mech`), and the
//! two facts the block check reads, whether any face has landwalk and the
//! subtype ids of the five basic land types (CR 301.5, 303.4, 702.5a,
//! 702.14c, 702.16a).
//!
//! Cost: built once with the program; `Program::face` stays one copy of a
//! prebuilt face, and the two facts are field reads. Nothing per event,
//! per decision or per slot.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_view::ce::part::Face;

/// The basic land types in [`Facts::basics`] order (CR 305.6).
const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// The program facts of the keyword mechanics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// Some row has landwalk (`Program::has_landwalk`).
    landwalk: bool,
    /// The basic land types' subtype ids, Plains to Forest
    /// (`Program::basic_land_subtypes`).
    basics: [u16; 5],
}

impl Facts {
    /// The facts of `rows`, compiled with the subtype table `st` (the one
    /// table the program's faces and filters share). A basic land type no
    /// card names gets an id no land has, which matches nothing.
    pub fn of(rows: &[Row], st: &Subtypes) -> Result<Self, String> {
        let mut basics = [0u16; 5];
        for (b, name) in basics.iter_mut().zip(BASICS) {
            *b = st.id(name)?;
        }
        Ok(Self {
            landwalk: rows.iter().any(|r| r.mech.landwalk != 0),
            basics,
        })
    }

    /// Whether some face has landwalk.
    pub fn landwalk(&self) -> bool {
        self.landwalk
    }

    /// The basic land types' subtype ids, Plains, Island, Swamp, Mountain,
    /// Forest.
    pub fn basics(&self) -> [u16; 5] {
        self.basics
    }
}

/// `base` with the face bytes of `r`'s keyword mechanics: attachment kind,
/// enchant restriction, protection colours, landwalk types.
pub fn face(r: &Row, base: Face) -> Face {
    Face {
        attach: r.mech.attach,
        enchant: r.mech.enchant,
        protection: r.mech.protection,
        landwalk: r.mech.landwalk,
        ..base
    }
}
