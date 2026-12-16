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

    /// Whether an atom tests the characteristics of the permanent the candidate
    /// is attached to ([`atom::HOST`]), so [`Candidate::host`](super::Candidate::host)
    /// must be filled: shares the counters need, like [`Self::reads_worn`].
    pub fn reads_host(&self) -> bool {
        self.reads_counters()
            && self
                .atoms
                .iter()
                .take(usize::from(self.atoms_n))
                .any(|a| a.kind == atom::HOST)
    }
}
