//! The state-check stamp (08 "Data", "Algorithms"; CR 603.8; #601).
//!
//! One u32 after the state-entry count of the `trig_index` region, for all
//! live state entries together: the wrapping sum of the generations every
//! state condition's answer depends on. A condition's truth depends only on
//! the facets of its read-set ([`super::condition::read_set`]), the
//! controller it is asked for (`chars`' output generation), whether its
//! record is on the stack (the `PENDING` and `STACK` facets: `TriggerPend`,
//! `TriggerPut`, `PopStack` and a `ZoneMove` of the source write them) and the
//! entry set (the view's own generation). Each of these only goes up (D11),
//! so after a check the stamp is [`now`]; at the next check, equal means
//! every condition answers as before and nothing is newly on or off the
//! stack, so nothing can pend. A zeroed region never matches ([`now`] is
//! never 0), and a rebuild of the region may zero the stamp: the next check
//! then runs every condition, which never changes an answer.

use super::{Layout, condition, flags};
use crate::derive::{self, Buffer, ViewId};
use gx_state::event::facet::{self, FacetSet};

/// The facets every state condition's answer also depends on: whether its
/// record is on the stack.
const COMMON: FacetSet = facet::PENDING | facet::STACK;

// A trial puts the `CONTROL` generation back (`put_back_control`): the stamp may not hold it.
const _: () = {
    assert!(COMMON & facet::CONTROL == 0);
    let mut c = 0;
    while c < 64 {
        if let Some(f) = condition::read_set(c) {
            assert!(f & facet::CONTROL == 0);
        }
        c += 1;
    }
};

/// The union of the read-sets of the live state entries, or `None` when one
/// has no declared read-set (never gated).
pub fn read_sets<D: Buffer + ?Sized>(d: &D) -> Option<FacetSet> {
    let idx = super::read(d).ok()?;
    let mut all: FacetSet = 0;
    for (w, &word) in idx.live().iter().enumerate() {
        let mut m = word;
        while m != 0 {
            let i = w * 64 + m.trailing_zeros() as usize;
            m &= m - 1;
            let e = idx.entry(i);
            if e.flags & flags::STATE != 0 {
                all |= condition::read_set(e.condition)?;
            }
        }
    }
    Some(all)
}

/// The stamp now for read-set `facets`: the wrapping sum of the generation
/// of each facet in `facets` and [`COMMON`], of `chars`' output
/// ([`derive::CHARS_OUT`]) and of this view; a sum of 0 reads as 1.
pub fn now<D: Buffer + ?Sized>(d: &D, facets: FacetSet) -> u32 {
    let v = d.view();
    let mut m = facets | COMMON;
    let mut sum = 0u32;
    while m != 0 {
        let at = 4 * m.trailing_zeros() as usize;
        m &= m - 1;
        let mut w = [0u8; 4];
        if let Some(b) = v.generations.get(at..at + 4) {
            w.copy_from_slice(b);
        }
        sum = sum.wrapping_add(u32::from_le_bytes(w));
    }
    sum = sum
        .wrapping_add(v.view_generation(derive::CHARS_OUT))
        .wrapping_add(v.view_generation(ViewId::TrigIndex as usize));
    sum.max(1)
}

/// The stamp the last check stored; 0 for a zeroed or absent region.
pub fn get<D: Buffer + ?Sized>(d: &D) -> u32 {
    let v = d.view();
    Layout::of(v.trig_index.len(), v.s)
        .and_then(|l| v.trig_index.get(l.state_seen()..l.state_seen() + 4))
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(0, u32::from_le_bytes)
}

/// Stores stamp `s` for the next check.
pub fn set<D: Buffer + ?Sized>(d: &mut D, s: u32) {
    let v = d.view();
    let Some(l) = Layout::of(v.trig_index.len(), v.s) else {
        return;
    };
    if let Some(b) = d
        .parts()
        .trig_index
        .get_mut(l.state_seen()..l.state_seen() + 4)
    {
        b.copy_from_slice(&s.to_le_bytes());
    }
}

/// Whether the stamp the last check stored equals [`now`]: no condition's
/// answer can differ.
pub fn unchanged<D: Buffer + ?Sized>(d: &D, facets: FacetSet) -> bool {
    get(d) == now(d, facets)
}

/// Stores [`now`] after a check, so the generations its pends moved are in it.
pub fn stamp<D: Buffer + ?Sized>(d: &mut D, facets: FacetSet) {
    let s = now(&*d, facets);
    set(d, s);
}
