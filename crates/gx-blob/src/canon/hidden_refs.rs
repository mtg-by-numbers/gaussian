//! `gx-blob::canon::hidden_refs`: one stand-in numbering rule for every stored
//! reference to an object whose card currently lies in a hidden library or hand
//! (12 "Redact"; CR 400.2, 400.7, 401.2, 402.3; #7825).
//!
//! After `redact::hidden::renumber_hidden` renumbers hidden library and hand
//! cards onto their sorted slot pools with `HIDDEN_INCARNATION`, any remaining
//! `ObjRef` or 16-bit link tag naming a prior incarnation of one of those cards
//! still carries its original slot number. Zeroing such references breaks
//! play-on from a seat copy (`l.old == src` in LKI lookups, `0 -> SOURCELESS`).
//!
//! Instead, every distinct `(old_slot, old_inc)` referencing a hidden-pile slot
//! is mapped in public encounter order of [`visit_all_refs`] to a stand-in
//! `ObjRef { slot: STAND_IN_BASE + rank, incarnation: 1 }`:
//! - past every layout's `S` (`n8::S == 0x0800`), so it never resolves to a
//!   live slot (CR 400.7) and is untouched on a second `redact` (idempotent);
//! - within 12 bits (`0x0800..=0x0FFF`), so 16-bit link tags are lossless;
//! - non-zero and equal wherever the same old object was named, so LKI and
//!   play-on work identically to the full game;
//! - identical in twin stores whose hidden cards start in different slots.

use super::rewrite::{
    HIDDEN_NAMED, HIDDEN_SPELL, LinkValue, Skip, link_value, visit_all_refs, visit_all_refs_skip,
};
use super::{CanonError, PartsMut, W};
use crate::redact::hidden_from;
use gx_state::event::emit::LEFT_AT;
use gx_state::store::ObjRef;
use gx_state::zone::{self, HIDDEN_INCARNATION};

/// `w.acc[slot]` bit: slot holds a hidden library/hand card (`HIDDEN_INCARNATION`), or is free after a
/// player left.
const PILE_BIT: u64 = 1;
/// `w.acc[slot]` bit: slot is hidden from the viewing seat (library, hand, or face-down).
const OWNER_HIDDEN_BIT: u64 = 2;

/// First stand-in slot number: past every layout's `S` (`n8::S == 2048`) and
/// within the 12-bit slot field of a 16-bit link tag (`0x0800..=0x0FFF`).
pub const STAND_IN_BASE: u16 = gx_state::store::n8::S as u16;

/// Maximum distinct stand-in references representable in 12-bit link tags.
const STAND_IN_CAP: usize = 0x1000 - STAND_IN_BASE as usize;

/// Marks a tag-only entry in `w.edges` (no full `ObjRef` seen in Pass 1).
const TAG_BIT: u64 = 1 << 48;

const _: () = assert!(
    STAND_IN_BASE as usize >= gx_state::store::n8::S
        && STAND_IN_BASE < 0x1000
        && STAND_IN_CAP >= 1024
);

const fn is_hidden(inc: u16) -> bool {
    matches!(inc, HIDDEN_INCARNATION | HIDDEN_SPELL | HIDDEN_NAMED)
}

fn hidden_pile_ref(v: u32, hidden: &[u64]) -> Option<ObjRef> {
    let r = ObjRef::from_u32(v);
    (r.incarnation != 0
        && !is_hidden(r.incarnation)
        && hidden
            .get(usize::from(r.slot))
            .is_some_and(|&a| a & PILE_BIT != 0))
    .then_some(r)
}

fn owner_is_hidden(owner: u32, acc: &[u64]) -> bool {
    let o = ObjRef::from_u32(owner);
    acc.get(usize::from(o.slot))
        .map_or(o.slot >= STAND_IN_BASE, |&a| a & OWNER_HIDDEN_BIT != 0)
}

fn find_obj(edges: &[u64], n: usize, slot: u16, inc: u16) -> Option<u16> {
    let want = u64::from(slot) << 32 | u64::from(inc) << 16;
    edges
        .get(..n)?
        .iter()
        .find(|&&e| e & !0xFFFF == want)
        .map(|&e| e as u16)
}

/// Matches a 16-bit link tag `(slot, inc4)` to the latest (highest incarnation)
/// entry recorded for that slot with `inc & 0x000F == inc4 & 0x000F`, mirroring
/// the engine's own 4-bit tag resolution (`incarnation::tag_full`).
fn find_tag(edges: &[u64], n: usize, slot: u16, inc4: u16) -> Option<u16> {
    edges
        .get(..n)?
        .iter()
        .filter(|&&e| {
            ((e >> 32) as u16) == slot && ((((e >> 16) as u16) & 0x000F) == (inc4 & 0x000F))
        })
        .max_by_key(|&&e| (e >> 16) as u16)
        .map(|&e| e as u16)
}

fn insert_entry(edges: &mut [u64], n: &mut usize, entry_hi: u64) -> Result<u16, CanonError> {
    let cap = edges.len().min(STAND_IN_CAP);
    if *n >= cap {
        return Err(CanonError::Edges { cap });
    }
    let rank = *n as u16;
    edges[*n] = entry_hi | u64::from(rank);
    *n += 1;
    Ok(rank)
}

fn stand_in_obj(rank: u16) -> u32 {
    ObjRef {
        slot: STAND_IN_BASE + rank,
        incarnation: 1,
    }
    .to_u32()
}

fn stand_in_tag(rank: u16) -> u16 {
    ((STAND_IN_BASE + rank) & 0x0FFF) | (1 << 12)
}

fn mutant_skip() -> Skip {
    Skip {
        pending: gx_state::mutant::on("seat-copy-skips-hidden-pending"),
        stack_source: gx_state::mutant::on("seat-copy-skips-hidden-stack-source"),
        delayed: gx_state::mutant::on("seat-copy-skips-hidden-delayed"),
        shields: gx_state::mutant::on("seat-copy-skips-hidden-shield"),
        ce: gx_state::mutant::on("seat-copy-skips-hidden-ce"),
        links: gx_state::mutant::on("seat-copy-skips-hidden-links"),
    }
}

/// Replaces every stored reference and 16-bit link tag naming a slot that now
/// holds a hidden library or hand card (`HIDDEN_INCARNATION`), or, once a player has left, nothing, with a public
/// stand-in `ObjRef` in first-encounter order of [`visit_all_refs`].
/// Returns whether any reference was rewritten.
pub(super) fn stand_in(
    o: &mut PartsMut<'_>,
    w: &mut W<'_>,
    (seat, seats): (u8, usize),
) -> Result<bool, CanonError> {
    let mut any_pile = false;
    w.acc.fill(0);
    // CR 800.4a: the cards of a player who left are gone, their slots say nothing of whose they were, and a
    // name of one may be of a card that nobody was shown. So once a player has left, the slot of whatever is
    // gone is numbered like those of a pile.
    let left = o.header.seat_fields[LEFT_AT] != 0;
    for (a, s) in w.acc.iter_mut().zip(o.slots.iter()) {
        let gone = left && s.zone == zone::NONE;
        if s.incarnation == HIDDEN_INCARNATION || gone {
            *a |= PILE_BIT;
            any_pile = true;
        }
        if hidden_from(s.zone, s.known, seat, seats) {
            *a |= OWNER_HIDDEN_BIT;
        }
    }
    if !any_pile {
        return Ok(false);
    }
    let (mut n, mut err) = (0usize, None);
    // Pass 1: collect every full ObjRef naming a hidden-pile slot in encounter order.
    visit_all_refs(
        o,
        &mut |v| {
            if let Some(r) = hidden_pile_ref(v, w.acc)
                && find_obj(w.edges, n, r.slot, r.incarnation).is_none()
            {
                let hi = u64::from(r.slot) << 32 | u64::from(r.incarnation) << 16;
                err = err.or_else(|| insert_entry(w.edges, &mut n, hi).err());
            }
            v
        },
        &mut |_, _, t| t,
    );
    if let Some(e) = err {
        return Err(e);
    }
    // Pass 2: collect any 16-bit link tag naming a hidden-pile slot not matched by Pass 1.
    // Uses `rewrite::link_value` so blanked hidden-owner rows (`LinkValue::Blank`) stay untouched.
    visit_all_refs(o, &mut |v| v, &mut |link, owner, t| {
        if let LinkValue::Tag(slot, inc4) =
            link_value(link, owner, t, owner_is_hidden(owner, w.acc))
            && w.acc
                .get(usize::from(slot))
                .is_some_and(|&a| a & PILE_BIT != 0)
            && find_tag(w.edges, n, slot, inc4).is_none()
        {
            let hi = TAG_BIT | u64::from(slot) << 32 | u64::from(inc4) << 16;
            err = err.or_else(|| insert_entry(w.edges, &mut n, hi).err());
        }
        t
    });
    if let Some(e) = err {
        return Err(e);
    }
    if n == 0 {
        return Ok(false);
    }
    // Pass 3: rewrite all collected hidden-pile references and tags to their stand-ins.
    let skip = mutant_skip();
    visit_all_refs_skip(
        o,
        skip,
        &mut |v| {
            hidden_pile_ref(v, w.acc)
                .and_then(|r| find_obj(w.edges, n, r.slot, r.incarnation))
                .map_or(v, stand_in_obj)
        },
        &mut |link, owner, t| {
            if let LinkValue::Tag(slot, inc4) =
                link_value(link, owner, t, owner_is_hidden(owner, w.acc))
                && w.acc
                    .get(usize::from(slot))
                    .is_some_and(|&a| a & PILE_BIT != 0)
            {
                find_tag(w.edges, n, slot, inc4).map_or(t, stand_in_tag)
            } else {
                t
            }
        },
    );
    Ok(true)
}
