//! `gx-prog::casting`: a face's ways to cast it (CR 601.2b, 118.9), as the engine reads them
//! (`gx_view::ce::part::Program::casting`).
//!
//! A placeholder: the `casting` family replaces [`Casting`]'s one field with its
//! record. No program has one yet, so every table is empty.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One casting record of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Casting {
    /// Flag bits; 0 for none.
    pub flags: u8,
}

impl Casting {
    /// A record that changes nothing.
    pub const NONE: Casting = Casting { flags: 0 };
}
