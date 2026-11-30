//! `gx-prog::costmod`: a face's changes to what spells cost (CR 601.2f,
//! 118.7), as casting reads them (`gx_view::ce::part::Program::cost_mods`).
//!
//! A stub record: the costred family gives it its fields and flags; until
//! then every face answers no modifier.

/// One cost modifier of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CostMod {
    /// Flags the costred family defines; 0 for none.
    pub flags: u8,
}

impl CostMod {
    /// A modifier that changes nothing.
    pub const NONE: CostMod = CostMod { flags: 0 };
}
