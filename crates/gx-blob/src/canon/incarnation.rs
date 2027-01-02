//! `gx-blob::canon::incarnation`: per-slot incarnation renumbering for a seat's copy (12 "Redact";
//! CR 402.3, 400.7; #7953). Numbers non-hidden incarnations ascending from 1 with gap 2 unless
//! publicly linked (`a -> next_incarnation(a)`): visible/cast-bf current slot with `a` collected,
//! live `Lki` row `old -> new_ref`, or unpacked `Replace` `ZoneMove` from `a`.

use super::frames::replace_links_and_tags;
use super::hidden_refs::STAND_IN_BASE;
use super::rewrite::{HIDDEN_NAMED, HIDDEN_SPELL, LinkValue, link_value, visit_all_refs};
use super::{CanonError, PartsMut, W, used};
use crate::redact::hidden_from;
use gx_state::facts;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::LkiSpill;
use gx_state::zone::{self, HIDDEN_INCARNATION, next_incarnation};

const _: () = assert!(super::n8::EDGES <= u16::MAX as usize);
const _: () = assert!((HIDDEN_SPELL & 0xF) == 1 && (HIDDEN_NAMED & 0xF) == 2);

const LINKED: u64 = 1;
const NAMED_BIT: u64 = 1 << 16;
const HIDDEN_BIT: u64 = 1 << 17;

const fn is_hidden(inc: u16) -> bool {
    matches!(inc, HIDDEN_INCARNATION | HIDDEN_SPELL | HIDDEN_NAMED)
}

fn live_obj(v: u32, len: usize) -> Option<ObjRef> {
    let r = ObjRef::from_u32(v);
    (r.incarnation != 0 && !is_hidden(r.incarnation) && usize::from(r.slot) < len).then_some(r)
}

fn tag_full(link: u16, owner: u32, t: u16, len: usize, acc: &[u64]) -> Option<(u16, u16)> {
    let o = ObjRef::from_u32(owner);
    let owner_hidden = acc
        .get(usize::from(o.slot))
        .map_or(o.slot >= STAND_IN_BASE, |&a| a & HIDDEN_BIT != 0);
    let LinkValue::Tag(slot, inc4) = link_value(link, owner, t, owner_hidden) else {
        return None;
    };
    if t == 0 && gx_state::mutant::on("seat-copy-skips-zero-link-tag") {
        return None;
    }
    let raw = *acc
        .get(usize::from(slot))
        .filter(|_| usize::from(slot) < len)?;
    if raw & NAMED_BIT != 0 && matches!(inc4, 1 | 2) {
        return None;
    }
    let (now, diff) = (raw as u16, (raw as u16).wrapping_sub(inc4) & 0x000F);
    let base = if inc4 == 0 { 16 } else { inc4 };
    let full = if now != 0 && diff < now {
        now - diff
    } else {
        base
    };
    Some((slot, full))
}

fn sort_dedup(edges: &mut [u64], n: usize) -> usize {
    let s = edges.get_mut(..n).unwrap_or(&mut []);
    s.sort_unstable();
    let mut w = 0usize;
    for r in 0..s.len() {
        if w != 0 && (s[r] >> 16) == (s[w - 1] >> 16) {
            s[w - 1] |= s[r] & LINKED;
        } else {
            (s[w], w) = (s[r], w + 1);
        }
    }
    w
}

fn push(edges: &mut [u64], n: &mut usize, slot: u16, inc: u16, fl: u64) -> Result<(), CanonError> {
    if *n == edges.len() {
        *n = sort_dedup(edges, *n);
    }
    let cap = edges.len();
    *edges.get_mut(*n).ok_or(CanonError::Edges { cap })? =
        u64::from(slot) << 32 | u64::from(inc) << 16 | fl;
    *n += 1;
    Ok(())
}

fn lookup(w: &W<'_>, slot: u16, old: u16) -> u16 {
    let i = usize::from(slot);
    let (Some(&a), Some(&b)) = (w.pos.get(i), w.inv.get(i)) else {
        return old;
    };
    let s = w.edges.get(usize::from(a)..usize::from(b)).unwrap_or(&[]);
    let key = u64::from(slot) << 32 | u64::from(old) << 16;
    s.binary_search_by_key(&key, |&e| e & !0xFFFF)
        .map_or(old, |j| s[j] as u16)
}

fn assign(w: &mut W<'_>, n: usize) -> bool {
    let raw_adj = gx_state::mutant::on("seat-copy-keeps-raw-incarnation-neighbours");
    w.pos.fill(0);
    w.inv.fill(0);
    let (mut changed, mut i) = (false, 0);
    while i < n {
        let (slot, start, mut prev, mut linked, mut cur) =
            ((w.edges[i] >> 32) as usize, i, 0u16, false, 0u16);
        while i < n && (w.edges[i] >> 32) as usize == slot {
            let (entry, old) = (w.edges[i], (w.edges[i] >> 16) as u16);
            let adj = next_incarnation(prev) == old && (linked || raw_adj);
            let next = cur.saturating_add(2 - u16::from(adj));
            cur = if i == start { 1 } else { next };
            changed |= cur != old;
            w.edges[i] = (entry & !0xFFFF) | u64::from(cur);
            (prev, linked, i) = (old, entry & LINKED != 0, i + 1);
        }
        if let Some((p, e)) = w.pos.get_mut(slot).zip(w.inv.get_mut(slot)) {
            (*p, *e) = (start as u16, i as u16);
        }
    }
    changed
}

fn collect_links(o: &mut PartsMut<'_>, w: &mut W<'_>, n: &mut usize) -> Result<(), CanonError> {
    let len = o.slots.len();
    for (i, r) in o.links.iter().enumerate() {
        if used(o.links_free, i)
            && let Some((s, full)) = tag_full(r.link, r.owner, r.value, len, w.acc)
        {
            push(w.edges, n, s, full, 0)?;
        }
    }
    for (i, l) in o.lki.iter().enumerate() {
        if used(o.lki_free, i)
            && let (Some(a), Some(b)) = (live_obj(l.old, len), live_obj(l.new_ref, len))
            && a.slot == b.slot
            && next_incarnation(a.incarnation) == b.incarnation
        {
            push(w.edges, n, a.slot, a.incarnation, LINKED)?;
        }
    }
    let mut err = None;
    replace_links_and_tags(o.frames, o.control, o.slots, |is_link, link, a, b| {
        if is_link && b != 0 && !is_hidden(b) && (a as usize) < len {
            err = err.or_else(|| push(w.edges, n, a as u16, b, LINKED).err());
        } else if !is_link && let Some((s, full)) = tag_full(link, a, b, len, w.acc) {
            err = err.or_else(|| push(w.edges, n, s, full, 0).err());
        }
    });
    err.map_or(Ok(()), Err)
}

fn collect(
    o: &mut PartsMut<'_>,
    w: &mut W<'_>,
    (seat, seats): (u8, usize),
) -> Result<usize, CanonError> {
    let (len, mut n, mut err) = (o.slots.len(), 0usize, None);
    w.acc.fill(0);
    for (i, s) in o.slots.iter().enumerate() {
        let Some(a) = w.acc.get_mut(i) else { continue };
        *a = u64::from(hidden_from(s.zone, s.known, seat, seats)) * HIDDEN_BIT;
        if s.incarnation == HIDDEN_NAMED {
            *a |= NAMED_BIT;
        } else if s.incarnation != 0 && !is_hidden(s.incarnation) {
            *a |= u64::from(s.incarnation);
            err = err.or_else(|| push(w.edges, &mut n, i as u16, s.incarnation, 0).err());
        }
    }
    visit_all_refs(
        o,
        &mut |v| {
            if let Some(r) = live_obj(v, len) {
                if let Some(a) = w.acc.get_mut(usize::from(r.slot)) {
                    *a = (*a & !0xFFFF) | (*a & 0xFFFF).max(u64::from(r.incarnation));
                }
                err = err.or_else(|| push(w.edges, &mut n, r.slot, r.incarnation, 0).err());
            }
            v
        },
        &mut |_, _, t| t,
    );
    if let Some(e) = err {
        return Err(e);
    }
    collect_links(o, w, &mut n)?;
    let total = sort_dedup(w.edges, n);
    let bf = zone::battlefield(seats);
    let slice = w.edges.get_mut(..total).unwrap_or(&mut []);
    for (i, s) in o.slots.iter().enumerate() {
        let ok = s.zone != zone::NONE && s.incarnation > 1 && !is_hidden(s.incarnation);
        let vis = w.acc.get(i).is_some_and(|&a| a & HIDDEN_BIT == 0);
        let f = o.facts.get(i).copied().unwrap_or(0);
        if ok && (vis || (s.zone == bf && facts::get(f, facts::ZONE) != 0)) {
            let key = u64::from(i as u16) << 32 | u64::from(s.incarnation - 1) << 16;
            if let Ok(idx) = slice.binary_search_by_key(&key, |&e| e & !0xFFFF) {
                slice[idx] |= LINKED;
            }
        }
    }
    Ok(total)
}

/// Clears what the freed entries of the last-known spill pool still say of the rows they were of: nothing reads it, and
/// its numbers are the game's own (CR 402.3). Whether it said anything.
pub(super) fn wipe_freed(spill: &mut [LkiSpill], mut id: u16) -> bool {
    if gx_state::mutant::on("seat-copy-keeps-freed-spill") {
        return false;
    }
    let mut said = false;
    for _ in 0..spill.len() {
        let Some(e) = spill.get_mut(usize::from(id)) else {
            break;
        };
        said |= e.items.iter().any(|&x| x != 0);
        e.items.fill(0);
        id = e.next;
    }
    said
}

/// Renumbers every non-hidden incarnation in `o` per slot via [`visit_all_refs`].
pub(super) fn renumber(
    o: &mut PartsMut<'_>,
    w: &mut W<'_>,
    view: (u8, usize),
) -> Result<bool, CanonError> {
    if gx_state::mutant::on("seat-copy-shows-true-incarnation") {
        return Ok(false);
    }
    let n = collect(o, w, view)?;
    if !assign(w, n) {
        return Ok(false);
    }
    let len = o.slots.len();
    for (i, s) in o.slots.iter_mut().enumerate() {
        if s.incarnation != 0 && !is_hidden(s.incarnation) {
            s.incarnation = lookup(w, i as u16, s.incarnation);
        }
    }
    visit_all_refs(
        o,
        &mut |v| {
            live_obj(v, len).map_or(v, |r| {
                let incarnation = lookup(w, r.slot, r.incarnation);
                ObjRef {
                    slot: r.slot,
                    incarnation,
                }
                .to_u32()
            })
        },
        &mut |link, owner, t| {
            tag_full(link, owner, t, len, w.acc).map_or(t, |(s, full)| {
                (s & 0x0FFF) | ((lookup(w, s, full) & 0x000F) << 12)
            })
        },
    );
    Ok(true)
}
