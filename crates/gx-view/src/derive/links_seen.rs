//! The stamp of the check for ended links (09; CR 607.2a, 400.7, 702.95e).
//!
//! `gx-core`'s `control::links` frees the row of a link that has ended, at every check for
//! state-based actions. What ends one moves a generation that only goes up (D11):
//!
//! | The link pool holds | A link can have ended only after a move of |
//! |---|---|
//! | no link to an exiled card, no row that says whose ability made one, and no pair | `LINK`: a row was written |
//! | such rows (on a card in exile or an ability on the stack), no pair | `LINK`, `ZONE` (the card or its exiler moved), `STACK`, `PENDING`, `DELAYED` (what still asked for the cards is gone) |
//! | a pair | anything that changes a creature: never stamped |
//!
//! So a check that leaves nothing to free stores the sum of those generations and which of the two
//! first rows it is, and the next check looks at the pool only when the sum has moved. The stamp is a
//! cache in a word of `derived.generations` that no facet has ([`WORD`]): never saved, and 0, that of a
//! zeroed `derived`, never matches. It may go down, unlike a generation (D11): a sum over the words
//! must stop at `facet::COUNT`.

use super::{Buffer, CE_OUT_WORD};
use gx_state::event::facet::{self, FacetSet};

/// Word index of the stamp in `derived.generations`.
pub const WORD: usize = 62;

/// What moves as a link to an exiled card ends.
const ENDS: FacetSet = facet::LINK | facet::ZONE | facet::STACK | facet::PENDING | facet::DELAYED;

// The word is no facet's, and a trial puts the `CONTROL` generation back (`put_back_control`): the
// stamp may not hold it.
const _: () = assert!(facet::COUNT <= WORD && WORD < CE_OUT_WORD && ENDS & facet::CONTROL == 0);

fn word<D: Buffer + ?Sized>(d: &D, i: usize) -> u32 {
    let v = d.view();
    let b = v.generations.as_chunks::<4>().0.get(i);
    b.map_or(0, |b| u32::from_le_bytes(*b))
}

/// The stamp now: bit 0 says that the pool holds no such row, the rest is the sum.
fn now<D: Buffer + ?Sized>(d: &D, none: bool) -> u32 {
    let mut m = if none { facet::LINK } else { ENDS };
    let mut sum = 0u32;
    while m != 0 {
        sum = sum.wrapping_add(word(d, m.trailing_zeros() as usize));
        m &= m - 1;
    }
    sum << 1 | u32::from(none)
}

/// Whether nothing moved since [`set`] that can end a link.
#[inline]
pub fn fresh<D: Buffer + ?Sized>(d: &D) -> bool {
    let was = word(d, WORD);
    was != 0 && was == now(d, was & 1 != 0)
}

/// Stores the stamp of a check that left nothing to free; `none`: the pool holds no link to an exiled
/// card and no row that says whose ability made one. Not to be called while it holds a pair.
pub fn set<D: Buffer + ?Sized>(d: &mut D, none: bool) {
    let stamp = now(&*d, none);
    if let Some(b) = d
        .parts()
        .dr
        .generations
        .as_chunks_mut::<4>()
        .0
        .get_mut(WORD)
    {
        *b = stamp.to_le_bytes();
    }
}
