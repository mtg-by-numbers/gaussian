//! `gx-prog::filter::family`: the keyword-family atom's reads (CR 702.51a).
//! Its own file so `filter.rs` keeps room (under 750 lines).

use super::{Filter, atom};

impl Filter {
    /// Whether an atom tests a keyword family of the candidate's face, so
    /// [`Candidate::family`](super::Candidate::family) must be filled: the atom
    /// shares the printed kinds' need, so a site that fills those fills both.
    pub fn reads_family(&self) -> bool {
        self.reads_printed()
            && self
                .atoms
                .iter()
                .take(usize::from(self.atoms_n))
                .any(|a| a.kind == atom::FAMILY)
    }
}
