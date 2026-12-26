//! Walk-made entries for layer-6 granted statics (CR 113.10, 113.10b, 113.10c,
//! 613.1f, 613.6, 613.7a; design [06-layers.md](../../../../docs/hld/06-layers.md)).

use super::{ID, Walk, dep};
use crate::ce::part::{GrantedStatic, Op, layer, static_cond, zone_bit};
use crate::ce::{self, flag};
use crate::derive::{self, DeriveError, Facts};
use gx_state::event::emit::ce_scope;
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot, d06_layers::CeEntry};

/// Per-walk cursor over `Scratch.walk_made`, sorted by `ce::key` in `pos..len`.
pub(super) struct Buf<'w> {
    pub(super) entries: &'w mut [CeEntry; 64],
    pub(super) next_effect: u32,
    pub(super) pos: u8,
    pub(super) len: u8,
}

#[rustfmt::skip]
impl<'w> Buf<'w> {
    pub(super) fn new(entries: &'w mut [CeEntry; 64]) -> Self { Self { entries, next_effect: 0, pos: 0, len: 0 } }
    #[inline] pub(super) fn pending(&self) -> bool { self.pos < self.len }
    #[inline] pub(super) fn in_layer(&self, l: u8) -> bool { self.pos < self.len && self.entries.get(usize::from(self.pos)).is_some_and(|e| e.layer == l) }
    #[inline] pub(super) fn needs_merge(&self, l: u8, has_grants: bool) -> bool { has_grants && (l == layer::L6 || self.in_layer(l)) }
    #[inline] pub(super) fn needs_rules(&self, has_rules: bool, has_grants: bool) -> bool { has_rules || (has_grants && self.in_layer(layer::RULES)) }
    fn insert(&mut self, wm: CeEntry) -> Result<(), DeriveError> {
        let len = usize::from(self.len);
        if len >= self.entries.len() { return Err(DeriveError::Capacity(ID)); }
        let (k, mut at, pos) = (ce::key(&wm), len, usize::from(self.pos));
        while at > pos {
            let Some(&prev) = self.entries.get(at - 1) else { break };
            if ce::key(&prev) <= k { break; }
            if let Some(d) = self.entries.get_mut(at) { *d = prev; }
            at -= 1;
        }
        if let Some(d) = self.entries.get_mut(at) { *d = wm; }
        self.len += 1;
        Ok(())
    }
}

#[rustfmt::skip]
fn cond_reserve(f: &Facts<'_>, gs: &GrantedStatic<'_>, (o, s): (usize, &Slot)) -> Option<u16> {
    if gs.cond == static_cond::NONE { return Some(0); }
    let walk = ce::cond::walk_reserve(gs.cond, 0);
    if walk != 0 { return Some(walk); }
    if gs.cond >= static_cond::DYNAMIC { return ce::cond::dynamic_holds(f, o, s, gs.cond, gs.cond_arg).then_some(0); }
    static_cond::active(gs.cond, ce::any_monarch(f), true).then_some(0)
}

#[rustfmt::skip]
impl Walk<'_, '_> {
    /// Dispatches `Op::GrantStatic` creation or `Op::RemoveAll` revocation (CR 113.10).
    #[inline]
    pub(super) fn on_grant_op(&mut self, op: Op, routine: u16, mem: &[u32], ts: u32) -> Result<(), DeriveError> {
        if op == Op::GrantStatic { self.push_walk_made(mem, routine, ts)?; }
        else if op == Op::RemoveAll && self.made.pending() { self.revoke_walk_made(mem); }
        Ok(())
    }

    #[cold] #[inline(never)]
    fn push_walk_made(&mut self, mem: &[u32], routine: u16, grant_ts: u32) -> Result<(), DeriveError> {
        let Some(gs) = self.prog.granted_static(routine).filter(|g| g.parts > 0) else { return Ok(()); };
        let flags = flag::GRANTED | flag::WALK_MADE | if gs.parts > 1 { flag::MULTI } else { 0 };
        for o in derive::members(mem) {
            let Some(slot) = self.f.slots.get(o) else { continue };
            let Some(reserve) = cond_reserve(self.f, &gs, (o, slot)) else { continue };
            let (src, ts, mut eff) = (ObjRef { slot: o as u16, incarnation: slot.incarnation }.to_u32(), grant_ts.max(slot.timestamp), None);
            for j in 0..gs.parts {
                let Some(p) = ce::part_of(self.prog, routine, j) else { continue };
                if !layer::built(p.layer) || p.layer < layer::L6 { return Err(DeriveError::NotBuilt(ID)); }
                let effect = match eff {
                    Some(e) => e,
                    None => {
                        let e = self.made.next_effect as usize;
                        if e >= 32 * self.started.len() || e > usize::from(u16::MAX) { return Err(DeriveError::Capacity(ID)); }
                        self.made.next_effect = (e + 1) as u32; *eff.insert(e as u16)
                    }
                };
                self.made.insert(CeEntry {
                    src, ts, scope: ce_scope::NONE, routine, part: j, layer: p.layer,
                    record: ce::NO_RECORD, filter: 0, order: 0, value: 0, flags,
                    zones: zone_bit::BATTLEFIELD, text_map: 0, cluster: 0, effect, reserve,
                })?;
            }
        }
        Ok(())
    }
    #[cold] #[inline(never)]
    fn revoke_walk_made(&mut self, mem: &[u32]) {
        for wm in self.made.entries.get_mut(usize::from(self.made.pos)..usize::from(self.made.len)).unwrap_or(&mut []) {
            if derive::has(mem, wm.src as u16 as usize) && !derive::has(self.started, wm.effect as usize) { wm.flags |= flag::DORMANT; }
        }
    }
    #[cold] #[inline(never)]
    fn drain_made(&mut self, l: u8, before: Option<&CeEntry>, kw_from: &mut u64, mem: &mut [u32]) -> Result<(), DeriveError> {
        let limit = before.map(ce::key);
        while let Some(&wm) = (self.made.pos < self.made.len).then(|| self.made.entries.get(usize::from(self.made.pos))).flatten() {
            if wm.layer != l || limit.is_some_and(|k| ce::key(&wm) >= k) { break; }
            self.made.pos += 1;
            if l == layer::L6 && wm.flags & flag::CDA == 0 { self.keyword_counters(*kw_from, u64::from(wm.ts)); *kw_from = (*kw_from).max(u64::from(wm.ts)); }
            self.apply_entry(&wm, mem)?;
        }
        Ok(())
    }
}

/// Runs `dep::order` on layer `l`; stalls with `NotBuilt(Chars)` if layer `l` holds walk-made entries.
#[cold] #[inline(never)] #[rustfmt::skip]
pub(super) fn dep_order(w: &mut Walk<'_, '_>, l: u8, ents: &[u8], range: (usize, usize), kw_from: &mut u64, mem: &mut [u32]) -> Result<usize, DeriveError> {
    if w.made.in_layer(l) { return Err(DeriveError::NotBuilt(ID)); }
    let next = dep::order(w, l, ents, range, kw_from, mem)?;
    if l == layer::L6 && w.made.in_layer(layer::L6) { return Err(DeriveError::NotBuilt(ID)); }
    Ok(next)
}
/// Walks layer `l`, merging `ce` entries and pending walk-made entries by `ce::key`.
#[cold] #[inline(never)] #[rustfmt::skip]
pub(super) fn walk_layer(w: &mut Walk<'_, '_>, l: u8, ents: &[u8], (next, n): (&mut usize, usize), kw_from: &mut u64, mem: &mut [u32]) -> Result<(), DeriveError> {
    while *next < n && ce::layer_at(ents, *next) <= l {
        let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * *next..).unwrap_or(&[]));
        *next += 1;
        if w.made.in_layer(l) { w.drain_made(l, Some(&e), kw_from, mem)?; }
        if l == layer::L6 && e.flags & flag::CDA == 0 { w.keyword_counters(*kw_from, u64::from(e.ts)); *kw_from = (*kw_from).max(u64::from(e.ts)); }
        w.apply_entry(&e, mem)?;
    }
    if w.made.in_layer(l) { w.drain_made(l, None, kw_from, mem)?; }
    Ok(())
}
/// Prepares `next_effect` when `GRANTS_STATIC` is set in `head_flags`; returns that bit.
#[inline] #[rustfmt::skip]
pub(super) fn prep(w: &mut Walk<'_, '_>, head_flags: u16, ents: &[u8], n: usize) -> bool {
    let has = head_flags & ce::head::GRANTS_STATIC != 0;
    if has { init_next_effect(w, ents, n); }
    has
}
#[cold] #[inline(never)] #[rustfmt::skip]
fn init_next_effect(w: &mut Walk<'_, '_>, ents: &[u8], n: usize) {
    w.made.next_effect = (0..n).map(|i| u32::from(ce::effect_at(ents, i)) + 1).max().unwrap_or(0);
}
/// Merges any pending `layer::RULES` walk-made entries with `ce`'s rules entries.
#[inline] #[rustfmt::skip]
pub(super) fn walk_rules(w: &mut Walk<'_, '_>, ents: &[u8], next: &mut usize, n: usize, mem: &mut [u32]) -> Result<(), DeriveError> {
    if w.made.in_layer(layer::RULES) { let mut kw = 0; walk_layer(w, layer::RULES, ents, (next, n), &mut kw, mem)?; }
    Ok(())
}
