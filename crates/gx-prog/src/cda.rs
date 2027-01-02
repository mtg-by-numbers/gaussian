//! `gx-prog::cda`: a face's characteristic-defining abilities (CR 604.3, 613.3), as the engine reads them
//! (`gx_view::ce::part::Program::cda`).
//!
//! A placeholder: the `cda` family replaces [`Cda`]'s one field with its
//! record. No program has one yet, so every table is empty.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Bit of a face's colour byte (bits 0 to 4 WUBRG, bit 6 several): an ability of the face says which colours it has
/// (CR 604.3). The colours are in the byte already, for no effect comes before such an ability (CR 613.3); who asks is
/// a merged permanent, which has the abilities of each card under its top but not its colours (CR 702.140e). Devoid
/// says so by its keyword.
pub const COLOURS_BY_ABILITY: u8 = 1 << 7;

/// One cda record of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cda {
    /// Flag bits; 0 for none.
    pub flags: u8,
}

impl Cda {
    /// A record that changes nothing.
    pub const NONE: Cda = Cda { flags: 0 };
}
