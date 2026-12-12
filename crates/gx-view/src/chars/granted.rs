//! `gx-view::chars` granted abilities (layer 6): the walk's grant records and
//! the `chars` spill pool's canonical rewrite.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Granted
//! abilities"); layouts `06-ch-spill.toml` and `06-ch-entry.toml`.
//!
//! CR 113.10: an effect can grant an ability. CR 613.1f puts grants and
//! removals in layer 6, in timestamp order (613.7): a
//! [`GrantTrigger`](crate::ce::part::Op::GrantTrigger) part applied to a
//! member records its routine, and a
//! [`RemoveAll`](crate::ce::part::Op::RemoveAll) part applied to it drops
//! every grant recorded for it so far (113.10b), while a grant applied after
//! that adds again (113.10c). The walk over R applies the parts in that order,
//! so the record order is the timestamp order.
//!
//! The list is a cache derivable from `ce` and `chars`, so its home is the
//! derived view's own region ([D-ARCH1](../../../docs/hld/00-decisions.md)
//! rule 7): the `chars` spill pool. `ChEntry.spill` names a chain of 16-byte
//! `ChSpill` entries and `ChEntry.granted` counts its routines. Entry 0 is
//! the pool header — a u16 high-water mark one past the last used entry, 0
//! for an empty pool — so no chain starts at id 0 and a link of 0 ends one.
//! A game with no grant therefore holds a zero header, no chain and every
//! `chars_spill` byte zero.
//!
//! Canonical packing (chains in ascending slot order from entry 1, six
//! routines an entry, routines in walk order) makes an incremental walk
//! byte-equal to a full rebuild. `ChEntry.granted` counts at most 255: a slot
//! granted more than that lists its first 255.
//!
//! Nothing here allocates and nothing here reads the program: the routine ids
//! come from the parts `ce` built, and [`crate::trig_index`] serves them.

use super::{ID, cf, entry_at, grants_at, put_entry};
use crate::derive::{self, DeriveError, Refresh};
use gx_state::facts::chars_spill_kind;

/// Bytes of one `ChSpill` entry (`06-ch-spill.toml`).
const ENTRY: usize = 16;
/// Routines one entry holds (`items`, u16 x 6).
const ITEMS: usize = 6;
/// A grant word's slot bits, 16 to 26 (S is at most 1280).
const SLOT_MASK: u32 = 0x07FF_0000;
/// Shift of a grant word's kind byte.
const KIND_SHIFT: u32 = 27;

/// The pool header's high-water mark from a `chars_spill` region: one past the
/// last used entry, 0 when the pool is empty.
#[inline]
pub fn high_water(spill: &[u8]) -> u16 {
    spill
        .first_chunk::<2>()
        .map_or(0, |b| u16::from_le_bytes(*b))
}

/// A grant word of `kind` for `slot`: a routine, or a protection filter id.
#[inline]
const fn word(slot: usize, kind: u8, item: u16) -> u32 {
    ((kind as u32) << KIND_SHIFT) | ((slot as u32) << 16 & SLOT_MASK) | item as u32
}

/// The kind of grant word `x`.
#[inline]
const fn kind_of(x: u32) -> u8 {
    (x >> KIND_SHIFT) as u8 & 0x1f
}

/// The u16 at `at` of a 16-byte `ChSpill` entry; 0 past its end.
fn word_at(e: &[u8], at: usize) -> u16 {
    e.get(at..at + 2)
        .and_then(|x| <[u8; 2]>::try_from(x).ok())
        .map_or(0, u16::from_le_bytes)
}

/// The byte at `at` of a 16-byte `ChSpill` entry; 0 past its end.
fn byte_at(e: &[u8], at: usize) -> u8 {
    e.get(at).copied().unwrap_or(0)
}

/// Writes `v` at `at` of a 16-byte `ChSpill` entry; nothing past its end.
fn put_word(e: &mut [u8], at: usize, v: u16) {
    if let Some(d) = e.get_mut(at..at + 2) {
        d.copy_from_slice(&v.to_le_bytes());
    }
}

/// Writes `v` at byte `at` of a 16-byte `ChSpill` entry.
fn put_byte(e: &mut [u8], at: usize, v: u8) {
    if let Some(d) = e.get_mut(at) {
        *d = v;
    }
}

/// How many grants a walk table holds (word 0 is the count).
#[inline]
pub(super) fn len(table: &[u32]) -> usize {
    table.first().copied().unwrap_or(0) as usize
}

/// The records of a walk table of `len` grants.
#[inline]
fn records(table: &[u32], len: usize) -> &[u32] {
    table.get(1..1 + len).unwrap_or(&[])
}

/// The number of grants `records(table, len)` holds for `slot`.
fn count_of(table: &[u32], len: usize, slot: usize) -> usize {
    let want = (slot as u32) << 16 & SLOT_MASK;
    records(table, len)
        .iter()
        .filter(|&&x| x & SLOT_MASK == want)
        .count()
}

/// Appends one grant of `routine` on `slot`, in walk order. A full table is a
/// counted capacity stall (06 "Cost and allocation").
fn push(
    table: &mut [u32],
    len: &mut usize,
    slot: usize,
    (kind, item): (u8, u16),
) -> Result<(), DeriveError> {
    let Some(dst) = table.get_mut(*len + 1) else {
        return Err(DeriveError::Capacity(ID));
    };
    *dst = word(slot, kind, item);
    *len += 1;
    if let Some(n) = table.first_mut() {
        *n = *len as u32;
    }
    Ok(())
}

/// Records a layer-6 grant of `routine` on `slot`, in walk order. A full table
/// is a counted capacity stall (06 "Cost and allocation").
pub(super) fn grant(table: &mut [u32], slot: usize, routine: u16) -> Result<(), DeriveError> {
    let mut n = len(table);
    push(
        table,
        &mut n,
        slot,
        (chars_spill_kind::GRANTED_TRIGGER, routine),
    )
}

/// Records a layer-6 grant of protection from the filter `id` on `slot`
/// (CR 702.16a, 613.1f), in walk order.
pub(super) fn grant_protection(table: &mut [u32], slot: usize, id: u8) -> Result<(), DeriveError> {
    let mut n = len(table);
    push(
        table,
        &mut n,
        slot,
        (chars_spill_kind::GRANTED_PROTECTION, u16::from(id)),
    )
}

/// Drops the protection grants recorded for `slot` so far in this walk: the
/// object lost protection (CR 702.16a, 613.1f), its other grants stay.
pub(super) fn revoke_protection(table: &mut [u32], slot: usize) {
    drop_where(table, slot, |x| {
        kind_of(x) == chars_spill_kind::GRANTED_PROTECTION
    });
}

/// A layer-6 keyword part naming protection, applied to `slot`: an
/// `AddKeywords` part that grants a filtered quality records its id, a
/// `RemoveKeywords` part drops the ids recorded so far (CR 702.16a, 613.1f).
pub(super) fn protection_part(
    table: &mut [u32],
    slot: usize,
    (op, arg): (crate::ce::part::Op, u64),
) -> Result<(), DeriveError> {
    use crate::ce::part::Op;
    match op {
        Op::AddKeywords => match super::keyword::granted_filter_id(arg) {
            Some(id) => grant_protection(table, slot, id),
            None => Ok(()),
        },
        _ => {
            revoke_protection(table, slot);
            Ok(())
        }
    }
}

/// Records a layer-6 grant of landwalk `byte` on `slot` (CR 702.14a, 613.1f),
/// in walk order.
pub(super) fn grant_landwalk(table: &mut [u32], slot: usize, byte: u8) -> Result<(), DeriveError> {
    let mut n = len(table);
    push(
        table,
        &mut n,
        slot,
        (chars_spill_kind::GRANTED_LANDWALK, u16::from(byte)),
    )
}

/// Drops the landwalk grants recorded for `slot` so far in this walk: the
/// object lost landwalk (CR 702.14a, 613.1f), its other grants stay.
pub(super) fn revoke_landwalk(table: &mut [u32], slot: usize) {
    drop_where(table, slot, |x| {
        kind_of(x) == chars_spill_kind::GRANTED_LANDWALK
    });
}

/// A layer-6 keyword part naming landwalk, applied to `slot`: an `AddKeywords`
/// part records its landwalk byte, a `RemoveKeywords` part drops the bytes
/// recorded so far (CR 702.14a, 613.1f).
pub(super) fn landwalk_part(
    table: &mut [u32],
    slot: usize,
    (op, arg): (crate::ce::part::Op, u64),
) -> Result<(), DeriveError> {
    use crate::ce::part::Op;
    match op {
        Op::AddKeywords => match super::keyword::granted_landwalk_byte(arg) {
            Some(byte) => grant_landwalk(table, slot, byte),
            None => Ok(()),
        },
        _ => {
            revoke_landwalk(table, slot);
            Ok(())
        }
    }
}

/// Records what a member's part grants or removes, in the member's walk order:
/// a routine (`grants`, CR 113.10), a protection quality (`prot`, CR 702.16a),
/// and a landwalk byte (`walk`, CR 702.14a).
pub(super) fn record(
    table: &mut [u32],
    o: usize,
    grants: Option<Option<u16>>,
    prot: Option<(crate::ce::part::Op, u64)>,
    walk: Option<(crate::ce::part::Op, u64)>,
) -> Result<(), DeriveError> {
    match grants {
        Some(Some(routine)) => grant(table, o, routine)?,
        Some(None) => revoke(table, o),
        None => {}
    }
    if let Some(part) = prot {
        protection_part(table, o, part)?;
    }
    if let Some(part) = walk {
        landwalk_part(table, o, part)?;
    }
    Ok(())
}

/// Drops every grant recorded for `slot` so far in this walk (CR 113.10b).
/// The later grants, if any, keep their walk order (CR 113.10c).
pub(super) fn revoke(table: &mut [u32], slot: usize) {
    drop_where(table, slot, |_| true);
}

/// Drops the records of `slot` that `gone` names, keeping the others in order.
fn drop_where(table: &mut [u32], slot: usize, gone: fn(u32) -> bool) {
    let n = len(table);
    let keep = (slot as u32) << 16 & SLOT_MASK;
    let mut w = 0;
    for r in 0..n {
        let Some(&x) = table.get(1 + r) else { break };
        if x & SLOT_MASK == keep && gone(x) {
            continue;
        }
        if let Some(d) = table.get_mut(1 + w) {
            *d = x;
        }
        w += 1;
    }
    for r in w..n {
        if let Some(d) = table.get_mut(1 + r) {
            *d = 0;
        }
    }
    if let Some(x) = table.first_mut() {
        *x = w as u32;
    }
}

/// Layer 6's grants: rewrites the pool when this walk recorded one, or when the
/// pool still holds a list the walk may have emptied (CR 113.10, 613.1f). A
/// game with no grant writes nothing. `pool` is whether the pool held a chain
/// before the walk; with no member walked and no chain, nothing can have
/// moved.
#[inline(never)]
pub(super) fn after_commit(r: &mut Refresh<'_, '_, '_>, pool: bool) -> Result<bool, DeriveError> {
    if len(r.work.grants) == 0 && !pool {
        return Ok(false);
    }
    commit(r)
}

/// Keeps the pool when no list of R changed ([`lists_kept`]). Otherwise
/// rewrites it canonically and writes each slot's head and count into
/// `chars` (CR 113.10, 613.1f). Called after `refresh` committed R: the list
/// of a slot in R is this walk's, and the list of every other slot is read
/// back from the pool. Returns whether any slot's list content changed.
pub(super) fn commit(r: &mut Refresh<'_, '_, '_>) -> Result<bool, DeriveError> {
    let hi = r.parts.dr.high();
    let cap = r.parts.chars_spill.len() / ENTRY;
    let old_hw = usize::from(high_water(r.parts.chars_spill));
    // Every list as it was: the pool is canonical, so a rewrite would write
    // the bytes it holds (D11), and R's entries kept their links.
    if !r.full && lists_kept(r, hi, old_hw) {
        return Ok(false);
    }
    // The walk's records, then every other slot's read back from the pool.
    let mut len = len(r.work.grants);
    read_back(r, hi, old_hw, &mut len)?;
    let (changed, used) = account(r, hi, len, old_hw);
    // The header takes entry 0, so the pool holds one chain entry fewer than
    // its words: check before a byte moves (06 "Cost and allocation").
    if used + 1 > cap {
        return Err(DeriveError::Capacity(ID));
    }
    #[cfg(debug_assertions)]
    POOL_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    write_pool(r, hi, len, old_hw);
    Ok(changed)
}

#[cfg(debug_assertions)]
static POOL_WRITES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Rewrites of the grant pool since process start; compiled only under
/// `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn pool_writes() -> usize {
    POOL_WRITES.load(core::sync::atomic::Ordering::Relaxed)
}

/// Whether the walk gave every slot of R the list the pool holds for it. Only
/// a slot with a list is compared: when those slots' counts add up to the
/// records and each list matches, no record is left for any other slot.
fn lists_kept(r: &Refresh<'_, '_, '_>, hi: usize, hw: usize) -> bool {
    let len = len(r.work.grants);
    let mut left = len;
    let words = r.work.sets.get(..hi.div_ceil(32)).unwrap_or(&[]);
    for si in derive::members(words) {
        let (head, count) = grants_at(r.parts.chars, si);
        if count == 0 {
            continue;
        }
        let Some(rest) = left.checked_sub(usize::from(count)) else {
            return false;
        };
        left = rest;
        let (pool, table) = (&*r.parts.chars_spill, &*r.work.grants);
        if !unchanged(pool, table, (len, si), (hw, head, count)) {
            return false;
        }
    }
    left == 0
}

/// Reads back the chain of every slot outside R: its list is unchanged, so it
/// is packed as a walk record would have been, while the pool still holds the
/// old image.
fn read_back(
    r: &mut Refresh<'_, '_, '_>,
    hi: usize,
    old_hw: usize,
    len: &mut usize,
) -> Result<(), DeriveError> {
    for si in 0..hi {
        if derive::has(r.work.sets, si) {
            continue;
        }
        let (head, count) = grants_at(r.parts.chars, si);
        let chain = Chain {
            b: r.parts.chars_spill,
            cur: usize::from(head),
            next: 0,
            left: usize::from(count),
            i: 0,
            k: 0,
            kind: 0,
            hw: old_hw,
        };
        for item in chain {
            push(r.work.grants, len, si, item)?;
        }
    }
    Ok(())
}

/// A slot whose list content moved: bumps its `gen`, marks the abilities bit
/// and owes every index a re-test, as `chars::commit` does for `LOST_ALL`. A
/// head id that moves only because another slot's chain grew is not a change,
/// and is written without any of this: no reader keeps a head id. Returns
/// whether any list moved, and the chain entries the pool will need.
fn account(r: &mut Refresh<'_, '_, '_>, hi: usize, len: usize, old_hw: usize) -> (bool, usize) {
    let mut changed = false;
    let mut used = 0usize;
    for si in 0..hi {
        let k = count_of(r.work.grants, len, si);
        used += Runs::of(r.work.grants, len, si, k).count();
        if !derive::has(r.work.sets, si) {
            continue;
        }
        let (head, count) = grants_at(r.parts.chars, si);
        let same = usize::from(count) == k.min(u8::MAX as usize)
            && unchanged(
                r.parts.chars_spill,
                r.work.grants,
                (len, si),
                (old_hw, head, count),
            );
        if !same {
            changed = true;
            bump(r, si);
        }
    }
    (changed, used)
}

/// Writes the chains in ascending slot order and every slot's head and count.
/// Every byte past the new high-water mark goes back to zero, so a pool that
/// just emptied is all zero again.
fn write_pool(r: &mut Refresh<'_, '_, '_>, hi: usize, len: usize, old_hw: usize) {
    let mut at = 1usize;
    for si in 0..hi {
        let k = count_of(r.work.grants, len, si);
        let head = if k == 0 { 0 } else { at as u16 };
        let count = k.min(u8::MAX as usize) as u8;
        let (old_head, old_count) = grants_at(r.parts.chars, si);
        if old_head != head || old_count != count {
            let mut e = entry_at(r.parts.chars, si);
            e.spill = head;
            e.granted = count;
            put_entry(r.parts.chars, si, &e);
        }
        at = write_chain(r, si, (k, at), len);
    }
    let hw = if at > 1 { at } else { 0 };
    let from = ENTRY * hw;
    let to = (ENTRY * old_hw).min(r.parts.chars_spill.len());
    if from < to
        && let Some(tail) = r.parts.chars_spill.get_mut(from..to)
    {
        tail.fill(0);
    }
    if let Some(h) = r.parts.chars_spill.get_mut(..2) {
        h.copy_from_slice(&(hw as u16).to_le_bytes());
    }
}

/// Writes slot `si`'s `count` grants from entry `at` on, one entry for each
/// run of at most six of one kind, and returns the id of the next free entry.
fn write_chain(
    r: &mut Refresh<'_, '_, '_>,
    si: usize,
    (count, mut at): (usize, usize),
    len: usize,
) -> usize {
    let mut runs = Runs::of(r.work.grants, len, si, count).peekable();
    while let Some((kind, items, take)) = runs.next() {
        let next = if runs.peek().is_some() {
            (at + 1) as u16
        } else {
            0
        };
        if let Some(e) = r.parts.chars_spill.get_mut(ENTRY * at..ENTRY * at + ENTRY) {
            e.fill(0);
            put_word(e, 0, next);
            put_byte(e, 2, kind);
            put_byte(e, 3, take as u8);
            for (j, it) in items.iter().take(take).enumerate() {
                put_word(e, 4 + 2 * j, *it);
            }
        }
        at += 1;
    }
    at
}

/// The entries of a slot's walk records: runs of at most [`ITEMS`] grants of
/// one kind, in walk order, over the first `left` records of the slot.
struct Runs<'a> {
    it: core::iter::Copied<core::slice::Iter<'a, u32>>,
    slot: u32,
    left: usize,
}

impl<'a> Runs<'a> {
    /// The runs of `slot`'s first `left` records in `table` of `len` grants.
    fn of(table: &'a [u32], len: usize, slot: usize, left: usize) -> Self {
        Self {
            it: records(table, len).iter().copied(),
            slot: (slot as u32) << 16 & SLOT_MASK,
            left,
        }
    }

    /// The next record of the slot, if one is left to take.
    fn take(&mut self) -> Option<u32> {
        if self.left == 0 {
            return None;
        }
        let x = self.it.find(|&x| x & SLOT_MASK == self.slot)?;
        self.left -= 1;
        Some(x)
    }
}

impl Iterator for Runs<'_> {
    type Item = (u8, [u16; ITEMS], usize);

    fn next(&mut self) -> Option<Self::Item> {
        let first = self.take()?;
        let kind = kind_of(first);
        let mut items = [first as u16; ITEMS];
        let mut n = 1;
        while n < ITEMS && self.left != 0 {
            let Some(x) = self.it.clone().find(|&x| x & SLOT_MASK == self.slot) else {
                break;
            };
            if kind_of(x) != kind {
                break;
            }
            self.take();
            if let Some(d) = items.get_mut(n) {
                *d = x as u16;
            }
            n += 1;
        }
        Some((kind, items, n))
    }
}

/// Whether `slot`'s committed chain and the walk's records for it hold the
/// same routines in the same order. `(len, si)` and `(hw, head, count)` are
/// the two sides: the walk table's used length and slot, and the committed
/// chain's pool high-water mark, head and count.
fn unchanged(
    b: &[u8],
    table: &[u32],
    (len, si): (usize, usize),
    (hw, head, count): (usize, u16, u8),
) -> bool {
    let want = (si as u32) << 16 & SLOT_MASK;
    let mut recs = records(table, len)
        .iter()
        .filter(|&&x| x & SLOT_MASK == want)
        .map(|&x| (kind_of(x), x as u16));
    let mut chain = Chain {
        b,
        cur: usize::from(head),
        next: 0,
        left: usize::from(count),
        i: 0,
        k: 0,
        kind: 0,
        hw,
    };
    loop {
        match (recs.next(), chain.next()) {
            (None, None) => return true,
            (Some(a), Some(c)) if a == c => {}
            _ => return false,
        }
    }
}

/// The routines of the committed chain at `head` holding `count`, in walk
/// order: granted triggers and granted activated abilities alike, told
/// apart by the routine window the program serves them from.
pub(crate) fn routines(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = u16> + '_ {
    chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_TRIGGER)
        .map(|(_, r)| r)
}

/// The protection filter ids of the committed chain at `head` holding `count`,
/// in walk order (CR 702.16a, 613.1f): what `Program::granted_protection_filter`
/// serves.
pub(crate) fn protections(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = u8> + '_ {
    chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_PROTECTION)
        .map(|(_, id)| id as u8)
}

/// The landwalk bytes of the committed chain at `head` holding `count`, in
/// walk order (CR 702.14a, 702.14b, 613.1f).
pub fn landwalks(spill: &[u8], head: u16, count: u8) -> impl Iterator<Item = u8> + '_ {
    chain(spill, head, count)
        .filter(|&(k, _)| k == chars_spill_kind::GRANTED_LANDWALK)
        .map(|(_, byte)| byte as u8)
}

/// Every grant of the chain, with its kind.
fn chain(spill: &[u8], head: u16, count: u8) -> Chain<'_> {
    Chain {
        b: spill,
        cur: usize::from(head),
        next: 0,
        left: usize::from(count),
        i: 0,
        k: 0,
        kind: 0,
        hw: usize::from(high_water(spill)),
    }
}

/// One slot's committed chain, read a routine at a time.
struct Chain<'a> {
    /// The `chars_spill` region.
    b: &'a [u8],
    /// The entry the next routine is in.
    cur: usize,
    /// The entry after `cur`, or 0 at the end of the chain.
    next: usize,
    /// Routines left in the chain.
    left: usize,
    /// The next routine of `cur`.
    i: usize,
    /// Grants `cur` holds.
    k: usize,
    /// The kind of grant `cur` holds.
    kind: u8,
    /// One past the pool's last used entry.
    hw: usize,
}

impl Chain<'_> {
    /// Moves into `cur`: its routine count and its link. None when the chain
    /// names an entry outside the pool or an empty one (a stale link).
    fn enter(&mut self) -> Option<()> {
        if self.cur == 0 || self.cur >= self.hw {
            return None;
        }
        let e = self.b.get(ENTRY * self.cur..ENTRY * self.cur + ENTRY)?;
        self.k = usize::from(byte_at(e, 3));
        self.kind = byte_at(e, 2);
        self.next = usize::from(word_at(e, 0));
        self.i = 0;
        (self.k != 0).then_some(())
    }
}

impl Iterator for Chain<'_> {
    type Item = (u8, u16);

    fn next(&mut self) -> Option<(u8, u16)> {
        while self.left != 0 {
            if self.i == self.k {
                // The first entry is `head` itself; later ones follow `next`.
                if self.k != 0 {
                    self.cur = self.next;
                }
                self.enter()?;
                continue;
            }
            let at = ENTRY * self.cur + 4 + 2 * self.i;
            self.i += 1;
            self.left -= 1;
            let kind = self.kind;
            return self.b.get(at..at + 2).map(|x| {
                (
                    kind,
                    <[u8; 2]>::try_from(x).map(u16::from_le_bytes).unwrap_or(0),
                )
            });
        }
        None
    }
}

/// Bumps `slot`'s `gen` and marks the abilities field, as `commit` does for a
/// `LOST_ALL` flip.
fn bump(r: &mut Refresh<'_, '_, '_>, si: usize) {
    let mut e = entry_at(r.parts.chars, si);
    let (g, wrapped) = e.r#gen.overflowing_add(1);
    e.r#gen = if wrapped { 0 } else { g };
    e.changed |= cf::CHARS_ABILITIES;
    put_entry(r.parts.chars, si, &e);
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    if !r.full {
        r.parts.dr.set_chars_moved(si);
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_owed(which, si);
        }
    }
}
