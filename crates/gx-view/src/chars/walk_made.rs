//! Walk-made entries for layer-6 granted statics (CR 113.10, 113.10b, 113.10c,
//! 613.1f, 613.6, 613.7a; design [06-layers.md](../../../../docs/hld/06-layers.md)).

use super::{ID, Walk};
use crate::ce::part::{GrantedStatic, Op, Part, Program, layer, static_cond, zone_bit};
use crate::ce::{self, flag};
use crate::derive::{self, DeriveError, Facts};
use gx_state::event::emit::ce_scope;
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot, d06_layers::CeEntry};

/// A grant that would leave more entries than this pending is held folded: one entry a part,
/// whatever the number of its objects.
const FOLD: usize = 32;
/// Most parts of a static held folded.
const PARTS: usize = 8;

/// Per-walk cursor over `Scratch.walk_made`, sorted by `ce::key` in `pos..len`.
///
/// Each entry is one part of a granted static for one object. A grant past [`FOLD`]
/// is folded: its entry stands for the first object whose turn has not come, and `order` names two
/// member sets of `Scratch.walk_members`, taken from the end: every object it was made for, and
/// those still to come ([`fold`]). [`Walk::turn_made`] puts the next object in its place, so each
/// object's ability applies at its own timestamp and as its own effect (CR 613.7a), as unfolded.
pub(super) struct Buf<'w> {
    pub(super) entries: &'w mut [CeEntry; 64],
    pub(super) next_effect: u32,
    pub(super) pos: u8,
    pub(super) len: u8,
    pub(super) changes: u16,
    /// Member sets folded grants hold, from the last one down.
    pub(super) sets: u8,
}

/// The `order` word of a folded entry: the index of its set of objects still to come and of all its
/// objects; 0 for an entry of one object.
mod fold {
    pub(super) const fn word(left: usize, all: usize) -> u16 {
        left as u16 | (all as u16) << 8
    }
    pub(super) const fn sets(order: u16) -> (usize, usize) {
        ((order & 0xFF) as usize, (order >> 8) as usize)
    }
}

#[rustfmt::skip]
impl<'w> Buf<'w> {
    pub(super) fn new(entries: &'w mut [CeEntry; 64]) -> Self { Self { entries, next_effect: 0, pos: 0, len: 0, changes: 0, sets: 0 } }
    #[inline] pub(super) fn has_grants(&self) -> bool { self.next_effect != 0 }
    #[inline] pub(super) fn pending(&self) -> bool { self.pos < self.len }
    #[inline] pub(super) fn in_layer(&self, l: u8) -> bool { self.pos < self.len && self.entries.get(usize::from(self.pos)).is_some_and(|e| e.layer == l) }
    #[inline] pub(super) fn needs_merge(&self, l: u8, has_grants: bool) -> bool { has_grants && (l == layer::L6 || self.in_layer(l)) }
    #[inline] pub(super) fn needs_rules(&self, has_rules: bool, has_grants: bool) -> bool { has_rules || (has_grants && self.in_layer(layer::RULES)) }
    #[inline] pub(super) fn slice(&self) -> &[CeEntry] { self.entries.get(usize::from(self.pos)..usize::from(self.len)).unwrap_or(&[]) }
    pub(super) fn remove(&mut self, t: &CeEntry) {
        let (pos, len) = (usize::from(self.pos), usize::from(self.len));
        let Some(off) = self.slice().iter().position(|e| (e.layer, e.effect, e.part, e.src) == (t.layer, t.effect, t.part, t.src)) else { return };
        if off == 0 { self.pos += 1; return; }
        self.entries.copy_within(pos + off + 1..len, pos + off);
        self.len -= 1;
    }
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
        self.changes = self.changes.wrapping_add(1);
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

/// Builds entries granting `routine` at `grant_ts` makes on slot `o` (`walk_made` clears for probes).
#[rustfmt::skip]
pub(super) fn grant_entries(
    f: &Facts<'_>, prog: &dyn Program, (o, routine, grant_ts): (usize, u16, u32), walk_made: bool,
    mut alloc_effect: impl FnMut() -> Result<u16, DeriveError>, mut emit: impl FnMut(CeEntry, Part) -> Result<(), DeriveError>,
) -> Result<(), DeriveError> {
    let Some(gs) = prog.granted_static(routine).filter(|g| g.parts > 0) else { return Ok(()); };
    let Some(slot) = f.slots.get(o) else { return Ok(()); };
    let Some(reserve) = cond_reserve(f, &gs, (o, slot)) else { return Ok(()); };
    let flags = flag::GRANTED | if walk_made { flag::WALK_MADE } else { 0 } | if gs.parts > 1 { flag::MULTI } else { 0 };
    let (src, ts, mut eff) = (ObjRef { slot: o as u16, incarnation: slot.incarnation }.to_u32(), grant_ts.max(slot.timestamp), None);
    for j in 0..gs.parts {
        let Some(p) = ce::part_of(prog, routine, j) else { continue };
        if !layer::built(p.layer) || p.layer < layer::L6 { return Err(DeriveError::NotBuilt(ID)); }
        let effect = match eff { Some(e) => e, None => *eff.insert(alloc_effect()?) };
        emit(CeEntry { src, ts: ce::static_ts(&p, ts), scope: ce_scope::NONE, routine, part: j, layer: p.layer, record: ce::NO_RECORD,
            filter: 0, order: 0, value: 0, flags, zones: zone_bit::BATTLEFIELD, text_map: 0, cluster: 0, effect, reserve }, p)?;
    }
    Ok(())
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
        let cap = 32 * self.started.len();
        let parts = self.prog.granted_static(routine).map_or(0, |g| usize::from(g.parts));
        if parts <= PARTS && usize::from(self.made.len) + parts * derive::members(mem).count() > FOLD
            && self.push_folded(mem, (routine, grant_ts), cap)? { return Ok(()); }
        for o in derive::members(mem) {
            let (mut next, made) = (self.made.next_effect, &mut self.made);
            grant_entries(self.f, self.prog, (o, routine, grant_ts), true, || {
                let e = next as usize;
                if e >= cap || e > usize::from(u16::MAX) { return Err(DeriveError::Capacity(ID)); }
                next = (e + 1) as u32; Ok(e as u16)
            }, |entry, _| made.insert(entry))?;
            made.next_effect = next;
        }
        Ok(())
    }
    /// The member set `k` of `Scratch.walk_members`.
    fn made_set(&mut self, k: usize) -> Option<&mut [u32]> {
        self.sets.get_mut(k * self.stride..k * self.stride + self.words)
    }
    /// Takes a member set from the end for a folded grant; `None` when the fixed sets need the rest.
    fn take_set(&mut self) -> Option<usize> {
        let k = self.fixed.len().checked_sub(usize::from(self.made.sets)).filter(|&k| k > self.nfixed)?;
        self.made_set(k)?.fill(0);
        self.made.sets += 1;
        Some(k)
    }
    /// Pushes the parts of `routine` for the members of `mem` folded; `false`, with nothing pushed,
    /// when no member set is left for it.
    fn push_folded(&mut self, mem: &[u32], (routine, grant_ts): (u16, u32), cap: usize) -> Result<bool, DeriveError> {
        let (base, kept) = (self.made.next_effect, self.made.sets);
        let Some(all) = self.take_set() else { return Ok(false) };
        let mut parts = [None::<CeEntry>; PARTS];
        for o in derive::members(mem) {
            let effect = self.made.next_effect;
            let mut any = false;
            grant_entries(self.f, self.prog, (o, routine, grant_ts), true, || {
                if effect as usize >= cap || effect > u32::from(u16::MAX) { return Err(DeriveError::Capacity(ID)); }
                Ok(effect as u16)
            }, |e, _| {
                any = true;
                let first = parts.get_mut(usize::from(e.part)).ok_or(DeriveError::Capacity(ID))?;
                if first.is_none_or(|h| ce::key(&e) < ce::key(&h)) { *first = Some(e); }
                Ok(())
            })?;
            if any && let Some(s) = self.made_set(all) { derive::put(s, o, true); self.made.next_effect += 1; }
        }
        let mut heads = [None::<CeEntry>; PARTS];
        for (h, e) in heads.iter_mut().zip(parts).filter_map(|(h, e)| e.map(|e| (h, e))) {
            let Some(left) = self.take_set() else {
                (self.made.next_effect, self.made.sets) = (base, kept);
                return Ok(false);
            };
            let from = all * self.stride;
            self.sets.copy_within(from..from + self.words, left * self.stride);
            if let Some(s) = self.made_set(left) { derive::put(s, usize::from(e.src as u16), false); }
            *h = Some(CeEntry { order: fold::word(left, all), ..e });
        }
        for e in heads.into_iter().flatten() { self.made.insert(e)?; }
        Ok(true)
    }
    /// The object of folded entry `e` whose turn is next, taken from those still to come. All of
    /// them come after `e`'s own, so its timestamp or the object's own is the later one.
    fn next_folded(&mut self, e: &CeEntry) -> Option<CeEntry> {
        let (left, all) = fold::sets(e.order);
        if e.order == 0 { return None; }
        let rank = |s: &[u32], o: usize| derive::members(s).take_while(|&m| m < o).count() as u16;
        let set = self.sets.get(left * self.stride..left * self.stride + self.words)?;
        let slots = self.f.slots;
        let ts = |o: usize| slots.get(o).map_or(e.ts, |s| e.ts.max(s.timestamp));
        let o = derive::members(set).min_by_key(|&o| (ts(o), o))?;
        let of = self.sets.get(all * self.stride..all * self.stride + self.words)?;
        let base = e.effect.wrapping_sub(rank(of, usize::from(e.src as u16)));
        let src = ObjRef { slot: o as u16, incarnation: slots.get(o)?.incarnation }.to_u32();
        let next = CeEntry { src, ts: ts(o), effect: base.wrapping_add(rank(of, o)), ..*e };
        if let Some(s) = self.made_set(left) { derive::put(s, o, false); }
        Some(next)
    }
    /// Takes the first pending entry; the next object of a folded one goes in at its own key.
    #[cold] #[inline(never)]
    fn turn_made(&mut self) {
        let pos = usize::from(self.made.pos);
        // Engine point (CR 113.10a): wrong, a folded grant gives its ability to its first object alone.
        let next = self.made.entries.get(pos).copied().filter(|_| !gx_state::mutant::on("folded-grant-first-object-only"))
            .and_then(|e| self.next_folded(&e));
        let Some(next) = next else {
            self.made.pos += 1;
            if !self.made.pending() { self.made.sets = 0; }
            return;
        };
        let (k, len, mut at) = (ce::key(&next), usize::from(self.made.len), pos);
        while at + 1 < len && let Some(&e) = self.made.entries.get(at + 1) && ce::key(&e) < k {
            if let Some(d) = self.made.entries.get_mut(at) { *d = e; }
            at += 1;
        }
        if let Some(d) = self.made.entries.get_mut(at) { *d = next; }
    }
    /// Writes every folded entry of layer `l` out as one entry an object, for the dependency order
    /// (CR 613.8), which looks at each: more than the buffer holds is a capacity stall.
    pub(super) fn unfold_made(&mut self, l: u8) -> Result<(), DeriveError> {
        let mut at = usize::from(self.made.pos);
        while at < usize::from(self.made.len) {
            let Some(&e) = self.made.entries.get(at) else { break };
            if e.order == 0 || e.layer != l { at += 1; continue; }
            if let Some(d) = self.made.entries.get_mut(at) { d.order = 0; }
            let mut from = e;
            while let Some(next) = self.next_folded(&from) { self.made.insert(CeEntry { order: 0, ..next })?; from = next; }
            at = usize::from(self.made.pos);
        }
        Ok(())
    }
    /// What is left of pending entry `wm` when the objects in `mem` lose their abilities: every
    /// object of a folded entry is asked; one whose effect has started keeps it (CR 613.6).
    fn revoke_one(&mut self, wm: CeEntry, mem: &[u32]) -> Option<CeEntry> {
        let (mut from, mut first, mut kept) = (Some(wm), None, [0u32; super::MAX_WORDS]);
        while let Some(e) = from {
            let o = e.src as u16 as usize;
            // Engine point (CR 113.10b): wrong, a folded grant is lost by all its objects at once.
            if (derive::has(mem, o) || wm.order != 0 && gx_state::mutant::on("folded-grant-lost-by-all")) && !derive::has(self.started, e.effect as usize) {
                self.made.changes = self.made.changes.wrapping_add(1);
            } else if first.is_none() { first = Some(e); } else { derive::put(&mut kept, o, true); }
            from = self.next_folded(&e);
        }
        if wm.order != 0 && let Some(left) = self.made_set(fold::sets(wm.order).0) {
            for (d, k) in left.iter_mut().zip(kept) { *d = k; }
        }
        first
    }
    #[cold] #[inline(never)]
    fn revoke_walk_made(&mut self, mem: &[u32]) {
        let (pos, len) = (usize::from(self.made.pos), usize::from(self.made.len));
        let mut w = pos;
        for r in pos..len {
            let Some(&wm) = self.made.entries.get(r) else { break };
            let Some(wm) = self.revoke_one(wm, mem) else { continue };
            if let Some(d) = self.made.entries.get_mut(w) { *d = wm; }
            w += 1;
        }
        self.made.len = w as u8;
        // An entry whose first object lost it stands for a later one now.
        if let Some(e) = self.made.entries.get_mut(pos..w) { e.sort_unstable_by_key(ce::key); }
    }
    #[cold] #[inline(never)]
    fn drain_made(&mut self, l: u8, before: Option<&CeEntry>, kw_from: &mut u64, mem: &mut [u32]) -> Result<(), DeriveError> {
        let limit = before.map(ce::key);
        while let Some(&wm) = (self.made.pos < self.made.len).then(|| self.made.entries.get(usize::from(self.made.pos))).flatten() {
            if wm.layer != l || limit.is_some_and(|k| ce::key(&wm) >= k) { break; }
            self.turn_made();
            let wm = CeEntry { order: 0, ..wm };
            if l == layer::L6 && wm.flags & flag::CDA == 0 { self.keyword_counters(*kw_from, u64::from(wm.ts)); *kw_from = (*kw_from).max(u64::from(wm.ts)); }
            self.apply_entry(&wm, mem)?;
        }
        Ok(())
    }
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
/// Prepares `next_effect` when `GRANTS_STATIC` is set in `head_flags` and
/// refuses nested `Op::GrantStatic` (depth > 1) uniformly with `Capacity`; returns that bit.
#[inline] #[rustfmt::skip]
pub(super) fn prep(w: &mut Walk<'_, '_>, head_flags: u16, ents: &[u8], n: usize) -> Result<bool, DeriveError> {
    let has = head_flags & ce::head::GRANTS_STATIC != 0;
    if has { init_next_effect(w, ents, n)?; }
    Ok(has)
}
#[cold] #[inline(never)] #[rustfmt::skip]
fn init_next_effect(w: &mut Walk<'_, '_>, ents: &[u8], n: usize) -> Result<(), DeriveError> {
    let mut next = 0u32;
    for i in 0..n {
        next = next.max(u32::from(ce::effect_at(ents, i)) + 1);
        if ce::layer_at(ents, i) != layer::L6 { continue; }
        let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        if let Some(p) = ce::part_of(w.prog, e.routine, e.part) && p.op == Op::GrantStatic
            && let Some(gs) = w.prog.granted_static(p.arg as u16)
            && (0..gs.parts).any(|j| ce::part_of(w.prog, p.arg as u16, j).is_some_and(|gp| gp.op == Op::GrantStatic))
        { return Err(DeriveError::Capacity(ID)); }
    }
    w.made.next_effect = next;
    Ok(())
}
/// Merges any pending `layer::RULES` walk-made entries with `ce`'s rules entries.
#[inline] #[rustfmt::skip]
pub(super) fn walk_rules(w: &mut Walk<'_, '_>, ents: &[u8], next: &mut usize, n: usize, mem: &mut [u32]) -> Result<(), DeriveError> {
    if w.made.in_layer(layer::RULES) { let mut kw = 0; walk_layer(w, layer::RULES, ents, (next, n), &mut kw, mem)?; }
    Ok(())
}
