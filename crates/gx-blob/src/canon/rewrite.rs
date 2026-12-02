//! `gx-blob::canon::rewrite`: step 6 of canonical order, the rewrite of
//! every stored reference to CIx and every timestamp to its rank (12
//! "Algorithms": the order hook), over the copy `canon` writes.

use super::choice_edges::snap_host_at;
use super::{Parts, W, item, until_is_obj, used};
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Header, Lki, Slot};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
use gx_state::store::d10_combat::Combatant;
use gx_state::store::d11_copy_faces::Pile;
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::{self, END, status};

/// An ObjRef-form value with its slot replaced by that slot's CIx;
/// incarnation-0 values (none, a seat, a set id) unchanged.
fn re(v: u32, inv: &[u16]) -> u32 {
    let r = ObjRef::from_u32(v);
    match (r.incarnation, inv.get(usize::from(r.slot))) {
        (0, _) | (_, None) => v,
        (inc, Some(&c)) => ObjRef {
            slot: c,
            incarnation: inc,
        }
        .to_u32(),
    }
}

/// A `slot + 1` link (0 none) through `inv`.
fn re1(v: u16, inv: &[u16]) -> u16 {
    match v.checked_sub(1).and_then(|s| inv.get(usize::from(s))) {
        Some(&c) => c.saturating_add(1),
        None => v,
    }
}

/// A bitmap indexed by slot, re-indexed by CIx: bit `inv[s]` of `out` is
/// bit `s` of `src`. Walks the set bits only.
fn permute_bits(src: &[u32], inv: &[u16], out: &mut [u32]) {
    out.fill(0);
    for (i, word) in src.iter().enumerate() {
        let mut b = *word;
        while b != 0 {
            let s = i * 32 + b.trailing_zeros() as usize;
            b &= b - 1;
            let c = usize::from(inv.get(s).copied().unwrap_or(s as u16));
            if let Some(w) = out.get_mut(c / 32) {
                *w |= 1 << (c % 32);
            }
        }
    }
}

/// The regions of `out` that `canon` rewrites.
pub(super) struct PartsMut<'a> {
    pub(super) header: &'a mut Header,
    pub(super) slots: &'a mut [Slot],
    pub(super) free: &'a mut [u32],
    pub(super) order: &'a mut [u16],
    pub(super) lki: &'a mut [Lki],
    pub(super) pending: &'a mut [Pending],
    pub(super) delayed: &'a mut [Delayed],
    pub(super) trig: &'a mut [TrigMark],
    pub(super) shields: &'a mut [Shield],
    pub(super) ce: &'a mut [CeRecord],
    pub(super) locked: &'a mut [u32],
    pub(super) combatants: &'a mut [Combatant],
    pub(super) targets: &'a mut [ObjRef],
    pub(super) choices: &'a mut [u32],
    pub(super) counters: &'a mut [CounterCell],
    pub(super) links: &'a mut [LinkedAbilityRecord],
    pub(super) piles: &'a mut [Pile],
    pub(super) stickers: &'a mut [Sticker],
}

/// Rewrites the slot records' references and timestamps, the free bitmap
/// and the zone order (unordered segments sorted by CIx: their order is
/// engine noise, 12 "Decisions": zone order).
pub(super) fn rewrite_slots(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let inv = &*w.inv;
    for (s, r) in o.slots.iter_mut().zip(w.rank.iter()) {
        // The trigger-record sweep's hint is engine bookkeeping, not game
        // state: game-equal stores give one blob (08 "Lifetimes").
        s.status &= !status::MARK_SRC;
        s.attached = re(s.attached, inv);
        s.stack_source = re(s.stack_source, inv);
        s.attach_head = re1(s.attach_head, inv);
        s.attach_next = re1(s.attach_next, inv);
        if s.stack_source != 0
            && let Some(idx) = snap_host_at(s.choice_at, o.choices)
            && let Some(cell) = o.choices.get_mut(idx)
        {
            *cell = re(*cell, inv);
        }
        if s.timestamp != 0 && s.zone != zone::NONE {
            s.timestamp = *r;
        }
    }
    permute_bits(p.free, inv, o.free);
    for x in o.order.iter_mut().filter(|x| **x != END) {
        *x = inv.get(usize::from(*x)).copied().unwrap_or(*x);
    }
    for z in 0..=u8::MAX {
        if zone::repositions(z, p.n) {
            continue;
        }
        let Some(h) = zone::header_of(p.index, z).and_then(|h| p.zones.get(h)) else {
            continue;
        };
        let s = usize::from(h.start);
        if let Some(seg) = o.order.get_mut(s..s + usize::from(h.len)) {
            seg.sort_unstable();
        }
    }
}

/// Rewrites the named ObjRef fields of every row of a pool.
macro_rules! rw {
    ($pool:expr, $inv:ident: $($f:ident),+) => {
        for r in $pool.iter_mut() {
            $( r.$f = re(r.$f, $inv); )+
        }
    };
}

/// Rewrites every pool's references to CIx.
pub(super) fn rewrite_pools(w: &W<'_>, o: &mut PartsMut<'_>) {
    let inv = &*w.inv;
    rw!(o.lki, inv: old, new_ref, attached);
    rw!(o.pending, inv: source, subject);
    rw!(o.delayed, inv: source, named);
    rw!(o.trig, inv: source);
    rw!(o.shields, inv: source, recipient);
    rw!(o.combatants, inv: obj, target, declared_target);
    rw!(o.links, inv: owner);
    rw!(o.piles, inv: obj);
    rw!(o.stickers, inv: obj);
    for r in o.ce.iter_mut() {
        (r.src, r.scope) = (re(r.src, inv), re(r.scope, inv));
        if until_is_obj(r) {
            r.until = re(r.until, inv);
        }
    }
    for t in o.targets.iter_mut() {
        *t = ObjRef::from_u32(re(t.to_u32(), inv));
    }
}

/// Rewrites counter cells' owners, locked sets, and every ranked timestamp;
/// `next_ts` follows the last rank.
pub(super) fn rewrite_rest(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let inv = &*w.inv;
    for (i, c) in o.counters.iter_mut().enumerate() {
        if used(p.counters.1, i) {
            c.slot = inv.get(usize::from(c.slot)).copied().unwrap_or(c.slot);
        }
    }
    let words = p.locked.len() / ce_scope::SETS as usize;
    if words > 0 {
        for (src, out) in p.locked.chunks(words).zip(o.locked.chunks_mut(words)) {
            permute_bits(src, inv, out);
        }
    }
    let items = w.items.get(..w.n_items).unwrap_or(&[]);
    for (r, it) in items.iter().enumerate() {
        let rank = r as u32 + 1;
        let i = it.idx();
        match it.tag() {
            item::CE => o.ce.get_mut(i).map(|x| x.ts = rank),
            item::COUNTER => o.counters.get_mut(i).map(|x| x.stamp = rank),
            item::STICKER => o.stickers.get_mut(i).map(|x| x.ts = rank),
            _ => None,
        };
    }
    o.header.next_ts = w.n_items as u32 + 1;
}
