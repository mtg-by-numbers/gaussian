//! `gx-prog::cda`: a face's characteristic-defining abilities (CR 604.3, 613.3), as the engine reads them
//! (`gx_view::ce::part::Program::cda`).
//!
//! A placeholder: the `cda` family replaces [`Cda`]'s one field with its
//! record. No program has one yet, so every table is empty.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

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
