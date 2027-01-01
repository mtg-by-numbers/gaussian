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
                .any(|a| a.kind == atom::WORN || a.kind == atom::HAS_ATTACHED)
    }

    /// The attached-permanent descriptor of a [`HAS_ATTACHED`](atom::HAS_ATTACHED) atom,
    /// stored in `subs` as marked words ([`attached`]); `None` when the filter has none.
    pub fn attached_filter(&self) -> Option<AttachedFilter<'_>> {
        let a = self
            .atoms
            .iter()
            .take(usize::from(self.atoms_n))
            .find(|a| a.kind == atom::HAS_ATTACHED)?;
        let words = self.subs_run(a.value);
        let (head, ids) = words.split_at_checked(3)?;
        let [t, sc, c] = head else {
            return None;
        };
        let payload = |w: &u16| w & !attached::MARK;
        Some(AttachedFilter {
            types: payload(t),
            colours: (payload(sc) >> 8) as u8,
            controller: (payload(c) & 3) as u8,
            subtypes: ids,
        })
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

/// The layout of the descriptor a [`HAS_ATTACHED`](atom::HAS_ATTACHED) atom stores in
/// `Filter.subs`, every word marked in its top bit so a subtype run never matches it
/// (CR 205.3, 301.5, 303.4): word 0 is the required card-type mask, word 1 the colour mask in
/// the high byte, word 2 the controller relation in bits 0-1 and the subtype count in bits
/// 8-14, then the subtype ids.
pub mod attached {
    /// The marker set in every descriptor word.
    pub const MARK: u16 = 0x8000;
    /// Any controller.
    pub const ANY: u8 = 0;
    /// The filter's controller (CR 109.5).
    pub const YOU: u8 = 1;
    /// Another player (CR 102.3).
    pub const OPPONENT: u8 = 2;
}

/// The attached-permanent filter a [`HAS_ATTACHED`](atom::HAS_ATTACHED) atom asks of each
/// attachment (CR 301.5, 303.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachedFilter<'a> {
    /// Card types all required (02-signature bits).
    pub types: u16,
    /// Colours all required (02-signature bits).
    pub colours: u8,
    /// [`attached::ANY`], [`attached::YOU`] or [`attached::OPPONENT`].
    pub controller: u8,
    /// Subtype ids all required; each word still carries [`attached::MARK`].
    pub subtypes: &'a [u16],
}
