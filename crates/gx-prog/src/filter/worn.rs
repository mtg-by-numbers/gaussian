//! `gx-prog::filter::worn`: the attachment-state atom's reads (CR 700.9, 301.5,
//! 303.4). Its own file so `filter.rs` keeps room (under 750 lines).

use super::{Filter, atom};

impl Filter {
    /// Whether an atom tests the candidate's attachment state, so
    /// [`Candidate::worn`](super::Candidate::worn) must be filled: the atom
    /// shares the counters need, so a site that counts counters fills both.
    pub fn reads_worn(&self) -> bool {
        self.reads_counters()
            && self
                .atoms
                .iter()
                .take(usize::from(self.atoms_n))
                .any(|a| a.kind == atom::WORN)
    }
}
