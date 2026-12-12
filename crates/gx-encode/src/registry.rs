//! `gx-encode::registry`: encoders by name, and the check a net load makes.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Registry
//! and resolve"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A [`Registry`] is a value, never a global: the edge that owns it (a
//! server, a search driver, a test) builds it, registers what it links, and
//! hands it to whatever loads nets. [`Registry::builtin`] holds the
//! reference encoders; a downstream crate implements [`SeatEncoder`] (or
//! [`HiddenEncoder`]) and calls [`Registry::register_seat`] on the registry
//! it is handed. [`Registry::resolve`] is what loading a net does: the
//! header's encoder name and schema hash against what is registered, and a
//! hidden encoder refused for a seat.

use crate::encoder::{HiddenEncoder, SeatEncoder};
use crate::schema::Schema;

/// Why [`Registry::register_seat`] or [`Registry::register_hidden`] refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterError {
    /// The schema's name is empty.
    EmptyName,
    /// An encoder of this name is registered already.
    Duplicate(&'static str),
    /// The schema is malformed ([`Schema::check`]).
    Malformed(&'static str, &'static str),
    /// The schema's `hidden` flag disagrees with the trait it came through.
    HiddenFlag(&'static str),
}

/// Why [`Registry::resolve`] refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// No encoder of this name is registered.
    Unknown,
    /// The registered encoder's schema hash is not the one asked for.
    HashMismatch {
        /// The hash asked for (a net header's).
        want: u64,
        /// The registered schema's hash.
        have: u64,
    },
    /// The encoder reads hidden information and the caller is a seat.
    HiddenForSeat,
}

/// A registered encoder.
pub enum Entry {
    /// Reads one seat's view.
    Seat(Box<dyn SeatEncoder + Send + Sync>),
    /// Reads the whole store.
    Hidden(Box<dyn HiddenEncoder + Send + Sync>),
}

impl Entry {
    /// Its schema.
    pub fn schema(&self) -> &Schema {
        match self {
            Entry::Seat(e) => e.schema(),
            Entry::Hidden(e) => e.schema(),
        }
    }
}

/// What [`Registry::resolve`] found.
#[derive(Clone, Copy)]
pub enum Resolved<'r> {
    /// A seat encoder.
    Seat(&'r (dyn SeatEncoder + Send + Sync)),
    /// A hidden encoder (only when not resolving for a seat).
    Hidden(&'r (dyn HiddenEncoder + Send + Sync)),
}

/// Encoders by name, kept sorted.
#[derive(Default)]
pub struct Registry {
    entries: Vec<Entry>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Registry::default()
    }

    /// A registry holding the reference encoders ([`crate::rows::ROWS_1`],
    /// [`crate::rows::ROWS_2`] and [`crate::rows::ROWS_4`]).
    pub fn builtin() -> Self {
        let mut r = Registry::new();
        // The reference schema is a constant this crate's tests check; a
        // refusal here is a bug in that constant, so it is reported by the
        // registry staying without it, and `tests/registry.rs` fails.
        let _ = r.register_seat(Box::new(crate::rows::Rows1));
        let _ = r.register_seat(Box::new(crate::rows::Rows2));
        let _ = r.register_seat(Box::new(crate::rows::Rows4));
        r
    }

    fn place(&mut self, e: Entry, hidden: bool) -> Result<(), RegisterError> {
        let s = *e.schema();
        if s.name.is_empty() {
            return Err(RegisterError::EmptyName);
        }
        s.check()
            .map_err(|why| RegisterError::Malformed(s.name, why))?;
        if s.hidden != hidden {
            return Err(RegisterError::HiddenFlag(s.name));
        }
        match self
            .entries
            .binary_search_by(|x| x.schema().name.cmp(s.name))
        {
            Ok(_) => Err(RegisterError::Duplicate(s.name)),
            Err(i) => {
                self.entries.insert(i, e);
                Ok(())
            }
        }
    }

    /// Registers seat encoder `e` under its schema's name.
    pub fn register_seat(
        &mut self,
        e: Box<dyn SeatEncoder + Send + Sync>,
    ) -> Result<(), RegisterError> {
        self.place(Entry::Seat(e), false)
    }

    /// Registers hidden encoder `e` under its schema's name.
    pub fn register_hidden(
        &mut self,
        e: Box<dyn HiddenEncoder + Send + Sync>,
    ) -> Result<(), RegisterError> {
        self.place(Entry::Hidden(e), true)
    }

    /// The encoder registered under `name`.
    pub fn lookup(&self, name: &str) -> Option<&Entry> {
        self.entries
            .binary_search_by(|x| x.schema().name.cmp(name))
            .ok()
            .and_then(|i| self.entries.get(i))
    }

    /// Every registered encoder, sorted by name.
    pub fn list(&self) -> &[Entry] {
        &self.entries
    }

    /// What loading a net does: the encoder `name` names, if its schema
    /// hash is `hash`, refusing a hidden encoder when `for_seat`.
    pub fn resolve(
        &self,
        name: &str,
        hash: u64,
        for_seat: bool,
    ) -> Result<Resolved<'_>, ResolveError> {
        let e = self.lookup(name).ok_or(ResolveError::Unknown)?;
        let have = e.schema().hash();
        if have != hash {
            return Err(ResolveError::HashMismatch { want: hash, have });
        }
        match e {
            Entry::Seat(x) => Ok(Resolved::Seat(&**x)),
            Entry::Hidden(_) if for_seat => Err(ResolveError::HiddenForSeat),
            Entry::Hidden(x) => Ok(Resolved::Hidden(&**x)),
        }
    }

    /// [`Self::resolve`] for a seat: the seat encoder, or why not.
    pub fn resolve_seat(
        &self,
        name: &str,
        hash: u64,
    ) -> Result<&(dyn SeatEncoder + Send + Sync), ResolveError> {
        match self.resolve(name, hash, true)? {
            Resolved::Seat(e) => Ok(e),
            Resolved::Hidden(_) => Err(ResolveError::HiddenForSeat),
        }
    }
}
