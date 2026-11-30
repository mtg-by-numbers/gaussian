//! `gx-prog::enter`: how a face's permanent enters the battlefield (CR
//! 614.1c, 614.12), as the entering path reads it
//! (`gx_view::ce::part::Program::entry`).
//!
//! A stub record: the enter family gives it its fields and flags; until
//! then every face answers [`Entry::NONE`].

/// One face's entry: what its own replacement effects change as it enters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// Flags the enter family defines; 0 for none.
    pub flags: u8,
}

impl Entry {
    /// Nothing changes as it enters.
    pub const NONE: Entry = Entry { flags: 0 };
}
