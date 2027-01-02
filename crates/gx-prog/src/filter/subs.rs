//! `gx-prog::filter::subs`: the subtype runs of a [`Filter`](super::Filter)
//! (CR 205.3). An [`atom::SUBTYPE_IN`](super::atom::SUBTYPE_IN) atom's value
//! is `start | len << 8` into `Filter.subs`: `EQ` holds when the candidate has
//! any id of the run, `NE` when it has none. Runs are sorted and
//! deduplicated, and two equal runs in one filter share one.

use super::{Atom, Filter, SUBTYPE_CELLS, Subtypes, atom, cmp, needs};

/// Subtype ids a filter's runs hold, at most.
pub const MAX_SUBS: usize = 24;

/// Subtype id cells an object carries once layer 4 has changed them (CR
/// 205.3, 613.1d): a `chars` entry (06-ch-entry) and a filter
/// [`Candidate`](super::Candidate) hold eight, so a face's four plus added
/// ones fit; more is a capacity stall (02 "Subtypes in faces and filters").
pub const OBJECT_SUBTYPE_CELLS: usize = 8;

/// An object's subtype ids, empty cells 0.
pub type ObjectSubtypes = [u16; OBJECT_SUBTYPE_CELLS];

/// A face's subtype cells as an object's: its own first, the rest empty.
pub const fn object_subtypes(face: Subtypes) -> ObjectSubtypes {
    let [a, b, c, d, e, f] = face;
    [a, b, c, d, e, f, 0, 0]
}

const _: () = assert!(SUBTYPE_CELLS == 6 && OBJECT_SUBTYPE_CELLS == 8);

impl Filter {
    /// The run an atom `value` names; empty for a value that names none.
    pub fn subs_run(&self, value: i16) -> &[u16] {
        let (start, len) = ((value as u16 & 0xff) as usize, (value as u16 >> 8) as usize);
        self.subs
            .get(..usize::from(self.subs_n))
            .and_then(|used| used.get(start..start + len))
            .unwrap_or(&[])
    }

    /// Adds the run of `ids` (sorted, deduplicated) and returns the atom
    /// value naming it, reusing an equal run; `None` when the runs would pass
    /// [`MAX_SUBS`] ids or `ids` holds a 0 (the empty cell) or is empty.
    pub fn push_subs(&mut self, ids: &[u16]) -> Option<i16> {
        let mut buf = [0u16; MAX_SUBS];
        let sorted = buf.get_mut(..ids.len())?;
        sorted.copy_from_slice(ids);
        sorted.sort_unstable();
        let mut len = 0;
        for i in 0..sorted.len() {
            let x = *sorted.get(i)?;
            if len == 0 || sorted.get(len - 1) != Some(&x) {
                *sorted.get_mut(len)? = x;
                len += 1;
            }
        }
        let run = buf.get(..len)?;
        if run.first().is_none_or(|&id| id == 0) {
            return None;
        }
        let used = usize::from(self.subs_n);
        // An equal run already placed.
        if let Some(start) = self.subs.get(..used)?.windows(len).position(|w| w == run) {
            // Fits: start < MAX_SUBS and len <= MAX_SUBS, both small, so the pack stays under 0x8000.
            return Some((start | len << 8) as i16);
        }
        let dest = self.subs.get_mut(used..used + len)?;
        dest.copy_from_slice(run);
        self.subs_n = (used + len) as u8;
        // Fits: used + len <= MAX_SUBS (the slice above), so the pack stays under 0x8000.
        Some((used | len << 8) as i16)
    }

    /// An atom that no object without one of its subtypes passes, whatever else this asks: an atom of every clause.
    /// None where creature types are compared with another object's, which the object's own cells do not tell.
    pub fn asks_subtype(&self) -> Option<&Atom> {
        if !self.reads_subtypes() || self.needs & (needs::ATTACHED | needs::TARGETS) != 0 {
            return None;
        }
        let every = (1u8 << self.n) - 1;
        let mut atoms = self.atoms.iter().take(self.atoms_n.into());
        atoms.find(|a| {
            matches!(a.kind, atom::SUBTYPE | atom::SUBTYPE_IN)
                && a.cmp == cmp::EQ
                && a.clauses & every == every
        })
    }

    /// Whether an object with the subtypes `have` has one that the atom `a` names (CR 205.3). An id is never 0, the
    /// empty cell.
    #[inline(always)]
    pub fn has_subtype(&self, a: &Atom, have: &ObjectSubtypes) -> bool {
        if a.kind == atom::SUBTYPE {
            a.value != 0 && have.contains(&(a.value as u16))
        } else {
            self.subs_hit(a.value, have)
        }
    }

    /// Whether any of `have` is in the run `value` names.
    pub(super) fn subs_hit(&self, value: i16, have: &[u16]) -> bool {
        self.subs_run(value).iter().any(|id| have.contains(id))
    }
}
