//! `gx-blob::canon`: canonical order (CIx) by colour refinement.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Algorithms":
//! canonical order, steps 1 to 6; "Decisions": ties in canonical order);
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`n4::canon`] and [`n8::canon`] copy a store into the caller's `out`,
//! rewrite every stored reference there to its object's canonical index
//! (CIx) and its timestamps to ranks, and return a [`Canonical`] order: the
//! one [`ObjectOrder`] the codec's order hook accepts besides the identity,
//! and only for that `out`. Encoding `out` through it gives the canonical
//! blob ([`Canonical::encode`]). Nothing allocates: keys, ranks and the
//! permutation live in the caller's [`Work`].
//!
//! - **Keys.** key0 of a slot is a hash of what it is alone: its record
//!   without references, indexes or timestamp, its spilled counters, its
//!   position in an ordered zone (CR 401.2, 404.2, 405.1), and a mark per
//!   pool row (pending, delayed, trigger, shield, effect, combat, link,
//!   pile, sticker, LKI) that names it, hashed without its references.
//! - **Refinement.** At most four rounds over the reference edges (attached
//!   to, stack source, targets, pending and delayed pairs, shields, effect
//!   scopes and durations, attack targets, LKI old to new), both
//!   directions: `key[r+1](o) = mix(key[r](o), sum of mix(kind, key[r](p)))`.
//!   The sum is a multiset hash, so no neighbour list is sorted. A store with
//!   no edge runs no round.
//! - **Ranks.** Objects, effects, keyword counters and stickers are sorted
//!   by (timestamp, key, kind) and numbered from 1 (CR 613.7): ranks are
//!   never merged, and two items tied in timestamp take consecutive ranks
//!   in key order.
//! - **Order.** Slots below the high-water mark sort by (free, zone,
//!   position, key, rank); never-used slots follow in slot order, so the
//!   high-water mark keeps its meaning.
//!
//! A store with frames on the control stack or an open undo mark (an L1
//! blob) is refused with [`CanonError::Frames`] or [`CanonError::Mark`]:
//! frame payloads and undo records carry slot references whose rewrite is
//! not built (12 "L1 contents").

use crate::codec::{CodecError, ObjectOrder, Writer};
use crate::schema::mix;
use gx_state::event::emit::{ce_scope, dur, stack_word};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Header, Lki, Slot};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
use gx_state::store::d10_combat::Combatant;
use gx_state::store::d11_copy_faces::Pile;
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::{self, END, ZoneHeader};

mod rewrite;
use rewrite::{PartsMut, rewrite_pools, rewrite_rest, rewrite_slots};

/// Why a store has no canonical form here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CanonError {
    /// Frames are on the control stack: an L1 store (not built).
    Frames,
    /// An undo mark is open: an L1 store (not built).
    Mark,
    /// More reference edges than the work buffer holds.
    Edges {
        /// The buffer's capacity.
        cap: usize,
    },
    /// More ranked items than the work buffer holds.
    Items {
        /// The buffer's capacity.
        cap: usize,
    },
    /// The work buffer is not this store's size.
    Size,
}

/// Edge kinds (the low byte of a packed edge).
mod kind {
    pub const ATTACHED: u64 = 1;
    pub const STACK_SOURCE: u64 = 2;
    pub const TARGET: u64 = 3;
    pub const PENDING: u64 = 4;
    pub const DELAYED: u64 = 5;
    pub const SHIELD: u64 = 6;
    pub const CE_SCOPE: u64 = 7;
    pub const CE_UNTIL: u64 = 8;
    pub const ATTACKS: u64 = 9;
    pub const DECLARED: u64 = 10;
    pub const LKI: u64 = 11;
    /// Set on the incoming end of an edge.
    pub const IN: u64 = 0x80;
}

/// Rank item kinds, in tie order.
mod item {
    pub const SLOT: u8 = 0;
    pub const CE: u8 = 1;
    pub const COUNTER: u8 = 2;
    pub const STICKER: u8 = 3;
}

/// One item ranked by timestamp (CR 613.7), packed so that one integer
/// compare orders it by (timestamp, key, kind, index): timestamp in bits 96
/// to 127, key 32 to 95, kind 16 to 23, index 0 to 15.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Item(u128);

impl Item {
    const ZERO: Self = Self(0);

    fn new(ts: u32, key: u64, tag: u8, idx: usize) -> Self {
        Self(
            u128::from(ts) << 96
                | u128::from(key) << 32
                | u128::from(tag) << 16
                | (idx as u128 & 0xffff),
        )
    }

    fn tag(self) -> u8 {
        (self.0 >> 16) as u8
    }

    fn idx(self) -> usize {
        (self.0 & 0xffff) as usize
    }
}

/// The caller's work buffers for one store size: `S` slots, `E` edges, `R`
/// ranked items. [`n4::Work`] and [`n8::Work`] name the sizes.
#[derive(Clone)]
pub struct Work<const S: usize, const E: usize, const R: usize> {
    key: [u64; S],
    acc: [u64; S],
    pos: [u16; S],
    rank: [u32; S],
    perm: [u16; S],
    inv: [u16; S],
    sk: [u128; S],
    edges: [u64; E],
    items: [Item; R],
    n_edges: usize,
    n_items: usize,
    rounds: usize,
}

impl<const S: usize, const E: usize, const R: usize> Work<S, E, R> {
    /// Empty buffers.
    pub const ZERO: Self = Self {
        key: [0; S],
        acc: [0; S],
        pos: [0; S],
        rank: [0; S],
        perm: [0; S],
        inv: [0; S],
        sk: [0; S],
        edges: [0; E],
        items: [Item::ZERO; R],
        n_edges: 0,
        n_items: 0,
        rounds: 0,
    };

    /// The final key of the object in source slot `slot`.
    pub fn key(&self, slot: usize) -> Option<u64> {
        self.key.get(slot).copied()
    }

    /// The rank written for the object in source slot `slot` (0: none).
    pub fn rank(&self, slot: usize) -> Option<u32> {
        self.rank.get(slot).copied()
    }

    /// The canonical index of source slot `slot`.
    pub fn cix(&self, slot: usize) -> Option<usize> {
        self.inv.get(slot).map(|&c| usize::from(c))
    }

    /// The source slot of canonical index `cix`.
    pub fn slot(&self, cix: usize) -> Option<usize> {
        self.perm.get(cix).map(|&s| usize::from(s))
    }

    /// Refinement rounds the last `canon` ran (0 to 4).
    pub fn rounds(&self) -> usize {
        self.rounds
    }

    /// Reference edges the last `canon` found.
    pub fn edges(&self) -> usize {
        self.n_edges
    }
}

/// The canonical order of a store `canon` wrote, valid for that store only:
/// CIx `k` is slot `slot(k)` of it, and every reference in it already names
/// CIx. The codec's order hook accepts it for that store and no other.
pub struct Canonical<'a, St> {
    perm: &'a [u16],
    store: &'a St,
    slots: *const (),
}

impl<St> ObjectOrder for Canonical<'_, St> {
    fn slot(&self, cix: usize) -> Option<usize> {
        self.perm.get(cix).map(|&s| usize::from(s))
    }

    fn rewritten(&self, slots: *const ()) -> bool {
        core::ptr::eq(self.slots, slots)
    }
}

impl<'a, St: crate::codec::StoreCodec> Canonical<'a, St> {
    /// The store with every reference rewritten (its slots not yet moved).
    pub fn store(&self) -> &'a St {
        self.store
    }

    /// Encodes the canonical blob into `out`; returns its length.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, CodecError> {
        self.store.encode_with(self, out)
    }
}

/// The store regions `canon` reads, borrowed from one store.
struct Parts<'a> {
    n: usize,
    index: &'a [u8; 256],
    header: &'a Header,
    slots: &'a [Slot],
    free: &'a [u32],
    order: &'a [u16],
    zones: &'a [ZoneHeader],
    lki: (&'a [Lki], &'a [u32]),
    pending: (&'a [Pending], &'a [u32]),
    delayed: (&'a [Delayed], &'a [u32]),
    trig: (&'a [TrigMark], &'a [u32]),
    shields: (&'a [Shield], &'a [u32]),
    ce: (&'a [CeRecord], &'a [u32]),
    locked: &'a [u32],
    combatants: &'a [Combatant],
    targets: &'a [ObjRef],
    counters: (&'a [CounterCell], &'a [u32]),
    links: (&'a [LinkedAbilityRecord], &'a [u32]),
    piles: (&'a [Pile], &'a [u32]),
    stickers: (&'a [Sticker], &'a [u32]),
}

/// Is row `i` of a pool in use (its free bit clear).
fn used(mask: &[u32], i: usize) -> bool {
    mask.get(i / 32).is_some_and(|w| (w >> (i % 32)) & 1 == 0)
}

/// The rows of a pool in use, with their indexes.
fn rows<'a, T>(p: (&'a [T], &'a [u32])) -> impl Iterator<Item = (usize, &'a T)> {
    p.0.iter().enumerate().filter(move |(i, _)| used(p.1, *i))
}

/// The slot an ObjRef-form value names: none for incarnation 0 (no object, a
/// seat, a set id), else the slot and whether it still resolves.
fn obj(v: u32, slots: &[Slot]) -> Option<(usize, bool)> {
    let r = ObjRef::from_u32(v);
    if r.incarnation == 0 {
        return None;
    }
    let s = slots.get(usize::from(r.slot))?;
    Some((
        usize::from(r.slot),
        s.incarnation == r.incarnation && s.zone != zone::NONE,
    ))
}

/// Hash of bytes, eight at a time, with the crate's shape fold ([`mix`]).
fn hash_bytes(h: u64, b: &[u8]) -> u64 {
    let (words, tail) = b.as_chunks::<8>();
    let h = words.iter().fold(h, |h, w| mix(h, u64::from_le_bytes(*w)));
    tail.iter().fold(h, |h, x| mix(h, u64::from(*x)))
}

/// Hash of a record's wire bytes after `clear` zeroes its references.
fn digest<T: crate::schema::Wire + Copy>(row: &T, clear: impl Fn(&mut T)) -> u64 {
    let mut r = *row;
    clear(&mut r);
    let mut b = [0u8; 64];
    let n = T::BYTES.min(b.len());
    let ok = r.put(&mut Writer::new(&mut b)).is_ok();
    hash_bytes(
        mix(T::BYTES as u64, u64::from(ok)),
        b.get(..n).unwrap_or(&[]),
    )
}

/// The colour a reference contributes: the named slot's key, marked stale
/// when it no longer resolves; the raw value for a seat, set or none.
fn colour(v: u32, slots: &[Slot], key: &[u64]) -> u64 {
    match obj(v, slots) {
        Some((s, live)) => mix(key.get(s).copied().unwrap_or(0), u64::from(!live)),
        None => mix(0x5ea7, u64::from(v)),
    }
}

/// The work buffers as slices, so one body serves both store sizes.
struct W<'a> {
    key: &'a mut [u64],
    acc: &'a mut [u64],
    pos: &'a mut [u16],
    rank: &'a mut [u32],
    perm: &'a mut [u16],
    inv: &'a mut [u16],
    sk: &'a mut [u128],
    edges: &'a mut [u64],
    items: &'a mut [Item],
    n_edges: usize,
    n_items: usize,
}

impl W<'_> {
    /// Adds `m` to the key of the slot `v` names (a mark).
    fn mark(&mut self, slots: &[Slot], v: u32, m: u64) {
        if let Some((s, live)) = obj(v, slots)
            && let Some(k) = self.key.get_mut(s)
        {
            *k = k.wrapping_add(mix(m, u64::from(!live)));
        }
    }

    /// An edge `a -> b` of kind `k`; a seat or set end becomes a mark on
    /// the other end.
    fn edge(&mut self, slots: &[Slot], a: u32, b: u32, k: u64) -> Result<(), CanonError> {
        match (obj(a, slots), obj(b, slots)) {
            (Some((x, _)), Some((y, _))) => {
                let cap = self.edges.len();
                let e = self
                    .edges
                    .get_mut(self.n_edges)
                    .ok_or(CanonError::Edges { cap })?;
                *e = k | (x as u64) << 16 | (y as u64) << 32;
                self.n_edges += 1;
            }
            (Some(_), None) => self.mark(slots, a, mix(k, u64::from(b))),
            (None, Some(_)) => self.mark(slots, b, mix(k | kind::IN, u64::from(a))),
            (None, None) => {}
        }
        Ok(())
    }

    /// One item to rank.
    fn item(&mut self, ts: u32, key: u64, tag: u8, idx: usize) -> Result<(), CanonError> {
        let cap = self.items.len();
        let e = self
            .items
            .get_mut(self.n_items)
            .ok_or(CanonError::Items { cap })?;
        *e = Item::new(ts, key, tag, idx);
        self.n_items += 1;
        Ok(())
    }
}

/// Step 1: each object's position in an ordered zone (library, graveyard,
/// stack: CR 401.2, 404.2, 405.1), `END` elsewhere.
fn positions(p: &Parts<'_>, w: &mut W<'_>) {
    w.pos.fill(END);
    for z in 0..=u8::MAX {
        if !zone::repositions(z, p.n) {
            continue;
        }
        let seg = zone::header_of(p.index, z)
            .and_then(|h| p.zones.get(h))
            .and_then(|h| {
                let s = usize::from(h.start);
                p.order.get(s..s + usize::from(h.len))
            })
            .unwrap_or(&[]);
        for (i, &s) in seg.iter().enumerate() {
            if let Some(x) = w.pos.get_mut(usize::from(s)) {
                *x = i as u16;
            }
        }
    }
}

/// The spilled counters of `s`, hashed in chain order (kinds past three and
/// keyword counters; the stamp only as present or not, since it is ranked).
fn spilled(p: &Parts<'_>, s: &Slot) -> u64 {
    let mut h = 0;
    let mut at = s.spill;
    for _ in 0..p.counters.0.len() {
        let Some(c) = p.counters.0.get(usize::from(at)) else {
            break;
        };
        h = mix(h, u64::from(c.cell) | u64::from(c.stamp != 0) << 32);
        at = c.next;
    }
    h
}

/// Step 2: key0, what an object is alone (12 "Algorithms" step 2), packed
/// into six words. References, pool indexes and the timestamp are left out:
/// refinement and ranks carry them.
fn key0(p: &Parts<'_>, s: &Slot, pos: u16) -> u64 {
    let run = stack_word::run(s.targets_at).map_or(0, |(_, n)| n as u64);
    let w = [
        u64::from(s.incarnation)
            | u64::from(s.card) << 16
            | u64::from(s.face) << 32
            | u64::from(s.zone) << 40
            | u64::from(s.bits_owner) << 48
            | u64::from(s.known) << 56,
        u64::from(s.status)
            | u64::from(s.damage) << 16
            | u64::from(s.cast_x) << 32
            | u64::from(s.cast_flags) << 48,
        u64::from(s.counters_0) | u64::from(s.counters_1) << 32,
        u64::from(s.counters_2) | u64::from(s.stack_ability) << 32 | run << 48,
        u64::from(s.choice_at)
            | u64::from(s.pile) << 16
            | u64::from(s.cast_as) << 32
            | u64::from(s.down) << 40
            | u64::from(s.cmdr) << 48
            | u64::from(s.ctl_base) << 56,
        u64::from(s.base) | u64::from(s.origin) << 32 | u64::from(pos) << 48,
    ];
    let mut h = w.iter().fold(0x6b65_7930, |h, x| mix(h, *x));
    if s.zone == zone::NONE {
        // A free slot's timestamp is not ranked: it stays in its bytes.
        h = mix(h, u64::from(s.timestamp));
    }
    match s.spill {
        END => h,
        _ => mix(h, spilled(p, s)),
    }
}

/// Edges from the slot records: attached to, stack source, targets.
fn slot_edges(p: &Parts<'_>, w: &mut W<'_>, hi: usize) -> Result<(), CanonError> {
    for (i, s) in p.slots.iter().enumerate().take(hi) {
        let me = ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        w.edge(p.slots, me, s.attached, kind::ATTACHED)?;
        w.edge(p.slots, me, s.stack_source, kind::STACK_SOURCE)?;
        if let Some((first, n)) = stack_word::run(s.targets_at) {
            let run = p.targets.get(first..first + n).unwrap_or(&[]);
            for (k, t) in run.iter().enumerate() {
                w.edge(p.slots, me, t.to_u32(), mix(kind::TARGET, k as u64))?;
            }
        }
    }
    Ok(())
}

/// Marks and edges from the trigger, shield and LKI pools.
fn pool_edges(p: &Parts<'_>, w: &mut W<'_>) -> Result<(), CanonError> {
    let sl = p.slots;
    for (_, r) in rows(p.pending) {
        let d = digest(r, |x| (x.source, x.subject) = (0, 0));
        w.mark(sl, r.source, mix(d, 1));
        w.mark(sl, r.subject, mix(d, 2));
        w.edge(sl, r.source, r.subject, kind::PENDING)?;
    }
    for (_, r) in rows(p.delayed) {
        let d = digest(r, |x| (x.source, x.named) = (0, 0));
        w.mark(sl, r.source, mix(d, 3));
        w.mark(sl, r.named, mix(d, 4));
        w.edge(sl, r.source, r.named, kind::DELAYED)?;
    }
    for (_, r) in rows(p.trig) {
        w.mark(sl, r.source, digest(r, |x| x.source = 0));
    }
    for (_, r) in rows(p.shields) {
        let d = digest(r, |x| (x.source, x.recipient) = (0, 0));
        w.mark(sl, r.source, mix(d, 5));
        w.edge(sl, r.source, r.recipient, kind::SHIELD)?;
    }
    for (_, r) in rows(p.lki) {
        let d = digest(r, |x| (x.old, x.new_ref, x.attached) = (0, 0, 0));
        w.mark(sl, r.old, mix(d, 6));
        w.mark(sl, r.attached, mix(d, 7));
        w.edge(sl, r.old, r.new_ref, kind::LKI)?;
    }
    Ok(())
}

/// Whether a `ce` record's `until` is an ObjRef (06 "Durations").
fn until_is_obj(r: &CeRecord) -> bool {
    matches!(
        r.dur_kind,
        dur::WHILE_ON_BATTLEFIELD | dur::WHILE_CONTROLLED
    )
}

/// Marks and edges from effects, locked sets, combat, links, piles, stickers.
fn effect_edges(p: &Parts<'_>, w: &mut W<'_>) -> Result<(), CanonError> {
    let sl = p.slots;
    let words = p.locked.len() / ce_scope::SETS as usize;
    for (_, r) in rows(p.ce) {
        let d = digest(r, |x| (x.src, x.scope, x.ts, x.until) = (0, 0, 0, 0));
        w.mark(sl, r.src, mix(d, 8));
        w.edge(sl, r.src, r.scope, kind::CE_SCOPE)?;
        if until_is_obj(r) {
            w.edge(sl, r.src, r.until, kind::CE_UNTIL)?;
        }
        if let Some(k) = ce_scope::set(r.scope) {
            let set = p.locked.get(k * words..(k + 1) * words).unwrap_or(&[]);
            mark_set(w, set, d);
        }
    }
    for r in p.combatants.iter().filter(|c| c.obj != 0) {
        w.mark(
            sl,
            r.obj,
            digest(r, |x| (x.obj, x.target, x.declared_target) = (0, 0, 0)),
        );
        w.edge(sl, r.obj, r.target, kind::ATTACKS)?;
        w.edge(sl, r.obj, r.declared_target, kind::DECLARED)?;
    }
    for (_, r) in rows(p.links) {
        w.mark(sl, r.owner, digest(r, |x| x.owner = 0));
    }
    for (_, r) in rows(p.piles) {
        w.mark(sl, r.obj, digest(r, |x| x.obj = 0));
    }
    for (_, r) in rows(p.stickers) {
        w.mark(sl, r.obj, digest(r, |x| (x.obj, x.ts) = (0, 0)));
    }
    Ok(())
}

/// Marks each member of a locked set with its effect's digest.
fn mark_set(w: &mut W<'_>, set: &[u32], d: u64) {
    for (i, word) in set.iter().enumerate() {
        let mut b = *word;
        while b != 0 {
            let s = i * 32 + b.trailing_zeros() as usize;
            if let Some(k) = w.key.get_mut(s) {
                *k = k.wrapping_add(mix(d, 0x10c));
            }
            b &= b - 1;
        }
    }
}

/// Step 3: up to four rounds of colour refinement over the edges, both
/// directions; none when there is no edge.
fn refine(w: &mut W<'_>, hi: usize) -> usize {
    if w.n_edges == 0 {
        return 0;
    }
    for _ in 0..4 {
        w.acc.fill(0);
        for e in w.edges.get(..w.n_edges).unwrap_or(&[]) {
            let k = e & 0xffff;
            let (a, b) = ((e >> 16 & 0xffff) as usize, (e >> 32 & 0xffff) as usize);
            let (ka, kb) = (
                w.key.get(a).copied().unwrap_or(0),
                w.key.get(b).copied().unwrap_or(0),
            );
            if let Some(x) = w.acc.get_mut(a) {
                *x = x.wrapping_add(mix(k, kb));
            }
            if let Some(x) = w.acc.get_mut(b) {
                *x = x.wrapping_add(mix(k | kind::IN, ka));
            }
        }
        for (k, a) in w.key.iter_mut().zip(w.acc.iter()).take(hi) {
            *k = mix(*k, *a);
        }
    }
    4
}

/// Step 4's items: live objects, effects, keyword counters and stickers
/// that carry a timestamp, each with its final key.
fn rank_items(p: &Parts<'_>, w: &mut W<'_>, hi: usize) -> Result<(), CanonError> {
    w.n_items = 0;
    for (i, s) in p.slots.iter().enumerate().take(hi) {
        if s.zone != zone::NONE && s.timestamp != 0 {
            let key = w.key.get(i).copied().unwrap_or(0);
            w.item(s.timestamp, key, item::SLOT, i)?;
        }
    }
    for (i, r) in rows(p.ce).filter(|(_, r)| r.ts != 0) {
        let d = digest(r, |x| (x.src, x.scope, x.ts, x.until) = (0, 0, 0, 0));
        let mut key = mix(d, colour(r.src, p.slots, w.key));
        key = mix(key, colour(r.scope, p.slots, w.key));
        if until_is_obj(r) {
            key = mix(key, colour(r.until, p.slots, w.key));
        }
        w.item(r.ts, key, item::CE, i)?;
    }
    for (i, c) in rows(p.counters).filter(|(_, c)| c.stamp != 0) {
        let owner = w.key.get(usize::from(c.slot)).copied().unwrap_or(0);
        let key = mix(owner, u64::from(c.cell));
        w.item(c.stamp, key, item::COUNTER, i)?;
    }
    for (i, r) in rows(p.stickers).filter(|(_, r)| r.ts != 0) {
        let key = mix(
            digest(r, |x| (x.obj, x.ts) = (0, 0)),
            colour(r.obj, p.slots, w.key),
        );
        w.item(r.ts, key, item::STICKER, i)?;
    }
    Ok(())
}

/// Step 4: ranks 1.. by (timestamp, key, kind): never merged (CR 613.7).
fn ranks(w: &mut W<'_>) {
    let items = w.items.get_mut(..w.n_items).unwrap_or(&mut []);
    items.sort_unstable();
    w.rank.fill(0);
    for (r, it) in items.iter().enumerate() {
        if it.tag() == item::SLOT
            && let Some(x) = w.rank.get_mut(it.idx())
        {
            *x = r as u32 + 1;
        }
    }
}

/// Steps 5 and 6: slots below `hi` sorted by (free, zone, position, key,
/// rank); never-used slots after, in slot order. Each slot's sort key is
/// packed into one `u128` (free 1 bit, zone 8, position 16, the key's top 54
/// bits, rank 32, slot 16), so the sort compares integers. Fills `perm` and
/// `inv`.
fn sort_slots(p: &Parts<'_>, w: &mut W<'_>, hi: usize) {
    for (i, x) in w.sk.iter_mut().enumerate().take(hi) {
        let z = p.slots.get(i).map_or(zone::NONE, |s| s.zone);
        let pos = w.pos.get(i).copied().unwrap_or(END);
        let key = w.key.get(i).copied().unwrap_or(0) >> 10;
        let rank = w.rank.get(i).copied().unwrap_or(0);
        *x = u128::from(z == zone::NONE) << 126
            | u128::from(z) << 118
            | u128::from(pos) << 102
            | u128::from(key) << 48
            | u128::from(rank) << 16
            | i as u128;
    }
    if let Some(head) = w.sk.get_mut(..hi) {
        head.sort_unstable();
    }
    for (c, x) in w.perm.iter_mut().enumerate() {
        *x = match w.sk.get(c) {
            Some(k) if c < hi => *k as u16,
            _ => c as u16,
        };
    }
    for (c, &s) in w.perm.iter().enumerate() {
        if let Some(x) = w.inv.get_mut(usize::from(s)) {
            *x = c as u16;
        }
    }
}

/// Steps 1 to 6 over `p`, into `w`.
fn order(p: &Parts<'_>, w: &mut W<'_>) -> Result<usize, CanonError> {
    let hi = usize::from(p.header.slot_high).min(p.slots.len());
    if w.key.len() != p.slots.len() {
        return Err(CanonError::Size);
    }
    positions(p, w);
    w.key.fill(0);
    for (i, s) in p.slots.iter().enumerate().take(hi) {
        let k = key0(p, s, w.pos.get(i).copied().unwrap_or(END));
        if let Some(x) = w.key.get_mut(i) {
            *x = k;
        }
    }
    w.n_edges = 0;
    slot_edges(p, w, hi)?;
    pool_edges(p, w)?;
    effect_edges(p, w)?;
    let rounds = refine(w, hi);
    rank_items(p, w, hi)?;
    ranks(w);
    sort_slots(p, w, hi);
    Ok(rounds)
}

/// The whole of `canon` over borrowed regions: order, then the rewrite.
fn run(p: &Parts<'_>, w: &mut W<'_>, o: &mut PartsMut<'_>) -> Result<usize, CanonError> {
    let rounds = order(p, w)?;
    rewrite_slots(p, w, o);
    rewrite_pools(w, o);
    rewrite_rest(p, w, o);
    Ok(rounds)
}

macro_rules! canon_layout {
    ($($m:ident),+) => {$(
        #[doc = concat!("Canonical order of [`gx_state::store::", stringify!($m), "::Store`].")]
        pub mod $m {
            use super::{CanonError, Canonical, Parts, PartsMut, W, run};
            use gx_state::store::$m::{self as st, Store, S, N};

            /// Ranked items: slots, effects, counter cells, stickers.
            pub const ITEMS: usize = S + S / 4 + S / 8 + 8 * N;
            /// Reference edges.
            pub const EDGES: usize = 4 * S;
            /// The work buffers for this store size.
            pub type Work = super::Work<S, EDGES, ITEMS>;

            fn parts(g: &Store) -> Parts<'_> {
                Parts {
                    n: N,
                    index: &st::ZONE_HEADER_IDX,
                    header: &g.header,
                    slots: &g.slots,
                    free: &g.free,
                    order: &g.order,
                    zones: &g.zones,
                    lki: (&g.lki, &g.lki_free),
                    pending: (&g.pending, &g.pending_free),
                    delayed: (&g.delayed, &g.delayed_free),
                    trig: (&g.trig_records, &g.trig_free),
                    shields: (&g.shields, &g.shields_free),
                    ce: (&g.ce, &g.ce_free),
                    locked: g.locked.as_flattened(),
                    combatants: &g.combatants,
                    targets: &g.targets,
                    counters: (&g.counter_spill, &g.counter_free),
                    links: (&g.links, &g.links_free),
                    piles: (&g.piles, &g.piles_free),
                    stickers: (&g.stickers, &g.stickers_free),
                }
            }

            fn parts_mut(g: &mut Store) -> PartsMut<'_> {
                PartsMut {
                    header: &mut g.header,
                    slots: &mut g.slots,
                    free: &mut g.free,
                    order: &mut g.order,
                    lki: &mut g.lki,
                    pending: &mut g.pending,
                    delayed: &mut g.delayed,
                    trig: &mut g.trig_records,
                    shields: &mut g.shields,
                    ce: &mut g.ce,
                    locked: g.locked.as_flattened_mut(),
                    combatants: &mut g.combatants,
                    targets: &mut g.targets,
                    counters: &mut g.counter_spill,
                    links: &mut g.links,
                    piles: &mut g.piles,
                    stickers: &mut g.stickers,
                }
            }

            /// Copies `src` into `out` with every reference rewritten to CIx
            /// and every timestamp to its rank; returns the order to encode
            /// `out` with. `src` is never written.
            pub fn canon<'a>(
                src: &Store,
                work: &'a mut Work,
                out: &'a mut Store,
            ) -> Result<Canonical<'a, Store>, CanonError> {
                if src.control.depth != 0 {
                    return Err(CanonError::Frames);
                }
                if src.mark_buffer.is_open() {
                    return Err(CanonError::Mark);
                }
                *out = *src;
                let mut w = W {
                    key: &mut work.key,
                    acc: &mut work.acc,
                    pos: &mut work.pos,
                    rank: &mut work.rank,
                    perm: &mut work.perm,
                    inv: &mut work.inv,
                    sk: &mut work.sk,
                    edges: &mut work.edges,
                    items: &mut work.items,
                    n_edges: 0,
                    n_items: 0,
                };
                let rounds = run(&parts(src), &mut w, &mut parts_mut(out))?;
                let (n_edges, n_items) = (w.n_edges, w.n_items);
                work.rounds = rounds;
                work.n_edges = n_edges;
                work.n_items = n_items;
                let work: &'a Work = work;
                let out: &'a Store = out;
                Ok(Canonical {
                    perm: &work.perm,
                    slots: out.slots.as_ptr().cast(),
                    store: out,
                })
            }
        }
    )+};
}

canon_layout!(n4, n8);
