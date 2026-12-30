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
//!   to, stack source, snapshot host, targets, pending and delayed pairs,
//!   shields, effect scopes and durations, attack targets, LKI old to new,
//!   tag-valued links),
//!   both directions: `key[r+1](o) = mix(key[r](o), sum of mix(kind, key[r](p)))`.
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
use gx_state::event::emit::{
    ce_flag, ce_scope, dur, lki_row_ability, lki_row_attached, lki_row_attacked,
    lki_row_blocked_by, lki_row_blocking, lki_row_spell, stack_word,
};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d10_combat::CombatHeader;
use gx_state::zone::{self, END, HIDDEN_INCARNATION};

pub mod frames;
mod hidden;
pub mod hidden_refs;
mod incarnation;
mod key;
mod parts;
mod rewrite;
use key::{key0, mark_seat_facts, positions};
use parts::{Parts, PartsMut};
pub use parts::{n2, n4, n8};
use rewrite::{
    LinkValue, TS_MASK, To, link_owner_hidden, link_value, rank_rest, rewrite_pools, rewrite_rest,
    rewrite_slots,
};
pub use rewrite::{
    SNEAK_ALT_COST, is_seat_rule_link, is_tag_valued_link, is_ts_valued_link, link_tag,
};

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
    pub const LINK: u64 = 12;
    pub const CE_EXCL: u64 = 13;
    pub const BLOCKS: u64 = 14;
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

    fn ts(self) -> u32 {
        (self.0 >> 96) as u32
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
    was: [u16; S],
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
        was: [0; S],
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
    /// For a seat's copy alone ([`To::was`]); empty for the canonical form.
    was: &'a mut [u16],
    sk: &'a mut [u128],
    edges: &'a mut [u64],
    items: &'a mut [Item],
    n_edges: usize,
    n_items: usize,
}

impl W<'_> {
    /// Where each slot's object goes.
    fn to(&self) -> To<'_> {
        To {
            inv: self.inv,
            was: self.was,
        }
    }

    /// [`obj`]; for a seat's copy only an object that is still there, or the spell it was, since another
    /// that is gone and has the slot of a hidden card would tell that they are one card.
    fn named(&self, v: u32, slots: &[Slot]) -> Option<(usize, bool)> {
        let spell = ObjRef::from_u32(v).incarnation == rewrite::HIDDEN_SPELL;
        obj(v, slots).filter(|x| x.1 || spell || self.was.is_empty())
    }

    /// The digest `d` of row `i` of a pool whose rows keep their places in a seat's copy: there the place is
    /// something it shows, so it tells two equal rows apart.
    fn row(&self, i: usize, d: u64) -> u64 {
        match self.was.is_empty() {
            true => d,
            false => mix(d, i as u64 + 1),
        }
    }

    /// Adds `m` to the key of the slot `v` names (a mark).
    fn mark(&mut self, slots: &[Slot], v: u32, m: u64) {
        if let Some((s, live)) = self.named(v, slots)
            && let Some(k) = self.key.get_mut(s)
        {
            *k = k.wrapping_add(mix(m, u64::from(!live)));
        }
    }

    /// Records a directed reference edge `x -> y` of kind `k`.
    fn push_edge(&mut self, x: usize, y: usize, k: u64) -> Result<(), CanonError> {
        let cap = self.edges.len();
        let e = self
            .edges
            .get_mut(self.n_edges)
            .ok_or(CanonError::Edges { cap })?;
        // The slots have the bits above: a kind with its place is a hash of 64.
        *e = (k & 0xffff) | (x as u64) << 16 | (y as u64) << 32;
        self.n_edges += 1;
        Ok(())
    }

    /// An edge `a -> b` of kind `k`; a seat or set end becomes a mark on
    /// the other end.
    fn edge(&mut self, slots: &[Slot], a: u32, b: u32, k: u64) -> Result<(), CanonError> {
        match (self.named(a, slots), self.named(b, slots)) {
            (Some((x, _)), Some((y, _))) => self.push_edge(x, y, k)?,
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
                // Places 32 to 63 name what an activated ability paid (below).
                let place = if k < 32 { k } else { k + 32 };
                w.edge(p.slots, me, t.to_u32(), mix(kind::TARGET, place as u64))?;
            }
        }
        if s.stack_source != 0
            && s.cast_flags & gx_state::event::push_ability::ACTIVATED != 0
            && let Some((first, n)) = stack_word::run(s.choice_at)
        {
            for (k, &v) in p
                .choices
                .get(first..first + n)
                .unwrap_or(&[])
                .iter()
                .enumerate()
            {
                w.edge(p.slots, me, v, mix(kind::TARGET, (k + 32) as u64))?;
            }
        } else if s.stack_source == 0
            && p.facts
                .get(i)
                .is_some_and(|&fw| gx_state::facts::cast_for(fw, rewrite::SNEAK_ALT_COST))
            && let Some((first, 1)) = stack_word::run(s.choice_at)
            && let Some(target) = p.choices.get(first).copied().and_then(|v| v.checked_sub(1))
            && ObjRef::from_u32(target).incarnation != 0
        {
            w.edge(p.slots, me, target, mix(kind::TARGET, 32))?;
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
    for (i, r) in rows(p.delayed) {
        let d = w.row(i, digest(r, |x| (x.source, x.named) = (0, 0)));
        w.mark(sl, r.source, mix(d, 3));
        w.mark(sl, r.named, mix(d, 4));
        w.edge(sl, r.source, r.named, kind::DELAYED)?;
    }
    for (i, r) in rows(p.trig) {
        let d = w.row(i, digest(r, |x| x.source = 0));
        w.mark(sl, r.source, d);
    }
    for (i, r) in rows(p.shields) {
        let d = w.row(i, digest(r, |x| (x.source, x.recipient) = (0, 0)));
        w.mark(sl, r.source, mix(d, 5));
        w.edge(sl, r.source, r.recipient, kind::SHIELD)?;
    }
    for (i, r) in rows(p.lki) {
        let d = w.row(i, digest(r, |x| (x.old, x.new_ref, x.attached) = (0, 0, 0)));
        w.mark(sl, r.old, mix(d, 6));
        w.mark(sl, r.attached, mix(d, 7));
        w.edge(sl, r.old, r.new_ref, kind::LKI)?;
        held_marks(p, w, (r, d));
    }
    Ok(())
}

/// Marks the objects row `r` (digest `d`) names in its spill entries (CR 608.2h): what was
/// attached to it, what it blocked or attacked, and the targets of a spell it was, each by its place.
fn held_marks(p: &Parts<'_>, w: &mut W<'_>, (r, d): (&Lki, u64)) {
    let (att, na, _) = lki_row_attached(r, p.lki_spill);
    let (blk, nb, _) = lki_row_blocking(r, p.lki_spill);
    let hit = lki_row_attacked(r, p.lki_spill);
    let spell = lki_row_spell(r, p.lki_spill);
    let targets = spell.as_ref().map_or(&[][..], |s| s.targets());
    // An ability that left names its source, and its choices may name objects (CR 608.2h, 702.49c).
    let ability = lki_row_ability(r, p.lki_spill)
        .map(|a| a.source)
        .filter(|&s| s != 0);
    let choices = match ability {
        Some(_) => spell.as_ref().map_or(&[][..], |s| s.choices()),
        None => &[],
    };
    let named = [
        (11u64, att.get(..na).unwrap_or(&[])),
        (12, blk.get(..nb).unwrap_or(&[])),
        (13, targets),
        (14, hit.as_slice()),
        (15, ability.as_slice()),
        (16, choices),
    ];
    for (tag, words) in named {
        for (k, &v) in words.iter().enumerate() {
            w.mark(p.slots, v, mix(mix(d, tag), k as u64));
        }
    }
    for (k, v) in lki_row_blocked_by(r, p.lki_spill).enumerate() {
        w.mark(p.slots, v, mix(mix(d, 24), k as u64));
    }
}

/// A `ce` record with what names objects or time zeroed: its `until` stays
/// when it is a counter id (`dur::WHILE_COUNTER`), a turn's number
/// (`dur::END_OF_YOUR_NEXT_TURN`), a combat phase (`dur::END_OF_COMBAT_OF`), a seat (`dur::DURING_NEXT_TURN_OF`), a number of
/// phases (`dur::DURING_ADDED_COMBAT`) or a step's code (`dur::UNTIL_STEP`), which name no object, and
/// a live rules record zeroes its excluded `ObjRef` in `regs[0..2]` while
/// keeping any target seat in `regs[2]`.
fn blank_ce(x: &mut CeRecord) {
    let until = if matches!(
        x.dur_kind,
        dur::WHILE_COUNTER
            | dur::END_OF_YOUR_NEXT_TURN
            | dur::UNTIL_STEP
            | dur::END_OF_COMBAT_OF
            | dur::DURING_NEXT_TURN_OF
            | dur::DURING_ADDED_COMBAT
            | dur::WHILE_AFFECTED_TAPPED
            | dur::DURING_EXTRA_TURN
    ) {
        x.until
    } else {
        0
    };
    (x.src, x.scope, x.ts, x.until) = (0, 0, 0, until);
    if x.flags() & ce_flag::RULES != 0 {
        (x.regs[0], x.regs[1]) = (0, 0);
    }
}

/// Excluded `ObjRef` carried in `regs[0..2]` of a live rules record (0 if none).
pub(super) fn live_excl(r: &CeRecord) -> u32 {
    if r.flags() & ce_flag::RULES == 0 {
        return 0;
    }
    u32::from(r.regs[0] as u16) | (u32::from(r.regs[1] as u16) << 16)
}

/// Whether a `ce` record's `until` is an ObjRef (06 "Durations").
fn until_is_obj(r: &CeRecord) -> bool {
    matches!(
        r.dur_kind,
        dur::WHILE_ON_BATTLEFIELD
            | dur::WHILE_CONTROLLED
            | dur::WHILE_TAPPED
            | dur::WHILE_CONTROLLED_AND_TAPPED
            | dur::WHILE_PHASED_IN
            | dur::UNTIL_CAST
            | dur::WHILE_IN_EXILE
    )
}

/// How many block pairs the combat header `combat` says there are.
fn pairs(combat: &[u8]) -> usize {
    let at = core::mem::offset_of!(CombatHeader, n_pairs);
    let n = combat.get(at..at + 2).and_then(|b| b.first_chunk());
    n.map_or(0, |b| usize::from(u16::from_le_bytes(*b)))
}

/// Marks and edges from effects, locked sets, combat, links, piles, stickers.
fn effect_edges(p: &Parts<'_>, w: &mut W<'_>, view: Option<(u8, usize)>) -> Result<(), CanonError> {
    let sl = p.slots;
    let words = p.locked.len() / ce_scope::SETS as usize;
    for (i, r) in rows(p.ce) {
        let d = w.row(i, digest(r, blank_ce));
        w.mark(sl, r.src, mix(d, 8));
        w.edge(sl, r.src, r.scope, kind::CE_SCOPE)?;
        if until_is_obj(r) {
            w.edge(sl, r.src, r.until, kind::CE_UNTIL)?;
        }
        let excl = live_excl(r);
        if excl != 0 {
            w.mark(sl, excl, mix(d, 10));
            w.edge(sl, r.src, excl, kind::CE_EXCL)?;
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
    // The left rows (CR 508.5): the creature that was attacking, by the player it attacked.
    for r in p.combatants.iter().filter(|c| c.obj == 0) {
        let d = digest(r, |x| x.declared_target = 0);
        w.mark(sl, r.declared_target, mix(d, 15));
    }
    // The canonical form keeps the rows' places, so there the pairs say no more than the bytes.
    if !w.was.is_empty() {
        for b in p.block_pairs.iter().take(pairs(p.combat)) {
            let of = |row: u16| p.combatants.get(usize::from(row)).map_or(0, |c| c.obj);
            w.edge(sl, of(b.blocker), of(b.attacker), kind::BLOCKS)?;
        }
    }
    link_edges(p, w, view)?;
    for (i, r) in rows(p.piles) {
        let d = w.row(i, digest(r, |x| x.obj = 0));
        w.mark(sl, r.obj, d);
    }
    for (i, r) in rows(p.stickers) {
        let d = w.row(i, digest(r, |x| (x.obj, x.ts) = (0, 0)));
        w.mark(sl, r.obj, d);
    }
    Ok(())
}

/// Marks and edges from the linked-ability pool: tag-valued rows (`LINK`,
/// `HIDEAWAY`; CR 607.2a) strip the pre-canon slot from their digest and add
/// a reference edge to the tagged slot so canonical order ignores raw slots.
fn link_edges(p: &Parts<'_>, w: &mut W<'_>, view: Option<(u8, usize)>) -> Result<(), CanonError> {
    let sl = p.slots;
    for (_, r) in rows(p.links) {
        if is_seat_rule_link(r.link) {
            // The object that wrote it, and whatever has its slot now, are no part of it.
            continue;
        }
        let owner_hidden = link_owner_hidden(r.owner, sl, view);
        if let LinkValue::Tag(slot, inc) = link_value(r.link, r.owner, r.value, owner_hidden) {
            let d = digest(r, |x| (x.owner, x.value) = (0, x.value & 0xF000));
            w.mark(sl, r.owner, mix(d, 9));
            let y = usize::from(slot);
            if let Some(s) = sl.get(y) {
                let live = s.zone != zone::NONE && (s.incarnation & 0x000F) == inc;
                if !live && !w.was.is_empty() {
                    continue;
                }
                if let Some(k) = w.key.get_mut(y) {
                    *k = k.wrapping_add(mix(mix(d, 10), u64::from(!live)));
                }
                if let Some((x, _)) = w.named(r.owner, sl) {
                    w.push_edge(x, y, kind::LINK)?;
                }
            }
        } else if is_ts_valued_link(r.link) {
            // The timestamp bits are raw: the rank carries them (CR 613.7).
            w.mark(
                sl,
                r.owner,
                digest(r, |x| (x.owner, x.value) = (0, x.value & !TS_MASK)),
            );
        } else {
            w.mark(sl, r.owner, digest(r, |x| x.owner = 0));
        }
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
        let d = digest(r, blank_ce);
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
fn order(p: &Parts<'_>, w: &mut W<'_>, view: Option<(u8, usize)>) -> Result<usize, CanonError> {
    let hi = usize::from(p.header.slot_high).min(p.slots.len());
    if w.key.len() != p.slots.len() {
        return Err(CanonError::Size);
    }
    positions(p, w);
    w.key.fill(0);
    for (i, s) in p.slots.iter().enumerate().take(hi) {
        let facts = p.facts.get(i).copied().unwrap_or(0);
        let k = key0(p, s, facts, w.pos.get(i).copied().unwrap_or(END));
        // A seat's copy shows an object that is not hidden under its own number, which tells apart what it names.
        let own = w.was.get(i) == Some(&0) && s.incarnation != HIDDEN_INCARNATION;
        let k = if own { mix(k, i as u64 + 1) } else { k };
        if let Some(x) = w.key.get_mut(i) {
            *x = k;
        }
    }
    mark_seat_facts(p, w);
    w.n_edges = 0;
    slot_edges(p, w, hi)?;
    pool_edges(p, w)?;
    effect_edges(p, w, view)?;
    let rounds = refine(w, hi);
    rank_items(p, w, hi)?;
    ranks(w);
    sort_slots(p, w, hi);
    Ok(rounds)
}

/// The whole of `canon` over borrowed regions: order, then the rewrite.
fn run(p: &Parts<'_>, w: &mut W<'_>, o: &mut PartsMut<'_>) -> Result<usize, CanonError> {
    let rounds = order(p, w, None)?;
    rewrite_slots(p, w, o);
    rewrite_pools(p, w, o, None);
    rewrite_rest(p, w, o);
    rank_rest(p, w, o);
    Ok(rounds)
}
