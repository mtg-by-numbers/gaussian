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

/// The words of the key array [`sort`] orders: the largest layout's grant table
/// (`Scratch.grants`, S/2 words, word 0 the count).
const KEYS: usize = gx_state::scratch::n8::S / 2;
const _: () = assert!(gx_state::scratch::n4::S <= gx_state::scratch::n8::S);

/// The slot bits of a grant word, moved down.
#[inline]
const fn slot_of(x: u32) -> u32 {
    (x & SLOT_MASK) >> 16
}

/// Puts the walk's records in ascending slot order, each slot's own records
/// kept in the order they were recorded. The walk records part by part, so the
/// table is not sorted by slot; a sorted table is left alone. No allocation:
/// the keys (slot, place, record) sit in one fixed array.
fn sort(table: &mut [u32]) -> Result<(), DeriveError> {
    let n = len(table);
    let Some(recs) = table.get_mut(1..1 + n) else {
        return Ok(());
    };
    if recs.is_sorted_by_key(|&x| x & SLOT_MASK) {
        return Ok(());
    }
    let mut keyed = [0u64; KEYS];
    let Some(keys) = keyed.get_mut(..n) else {
        return Err(DeriveError::Capacity(ID));
    };
    for (i, (k, &x)) in keys.iter_mut().zip(recs.iter()).enumerate() {
        *k = u64::from(slot_of(x)) << 48 | (i as u64) << 32 | u64::from(x);
    }
    keys.sort_unstable();
    for (d, k) in recs.iter_mut().zip(keys.iter()) {
        *d = *k as u32;
    }
    #[cfg(debug_assertions)]
    RECORDS_READ.fetch_add(n, core::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// The records of `slot` in a table sorted by slot, from record `at` on; moves
/// `at` past them. Called for slots in ascending order, it reads each record
/// once. A record of an earlier slot left in front is not skipped: the run is
/// empty, and `at` stays short of the table's length.
fn take_run<'t>(table: &'t [u32], at: &mut usize, slot: usize) -> &'t [u32] {
    let want = (slot as u32) << 16 & SLOT_MASK;
    let rest = table.get(1 + *at..1 + len(table)).unwrap_or(&[]);
    let n = rest.iter().take_while(|&&x| x & SLOT_MASK == want).count();
    *at += n;
    #[cfg(debug_assertions)]
    RECORDS_READ.fetch_add(n, core::sync::atomic::Ordering::Relaxed);
    rest.get(..n).unwrap_or(&[])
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
///
/// The records are put in slot order once ([`sort`]), and each pass below
/// walks slots and records together ([`take_run`]): the work is the slots plus
/// the records, not their product.
pub(super) fn commit(r: &mut Refresh<'_, '_, '_>) -> Result<bool, DeriveError> {
    let hi = r.parts.dr.high();
    let cap = r.parts.chars_spill.len() / ENTRY;
    let old_hw = usize::from(high_water(r.parts.chars_spill));
    // Every list as it was: the pool is canonical, so a rewrite would write
    // the bytes it holds (D11), and R's entries kept their links.
    if !r.full && lists_kept(r, hi, old_hw)? {
        return Ok(false);
    }
    // The walk's records, then every other slot's read back from the pool.
    let mut len = len(r.work.grants);
    read_back(r, hi, old_hw, &mut len)?;
    sort(r.work.grants)?;
    let (changed, used) = account(r, hi, old_hw);
    // The header takes entry 0, so the pool holds one chain entry fewer than
    // its words: check before a byte moves (06 "Cost and allocation").
    if used + 1 > cap {
        return Err(DeriveError::Capacity(ID));
    }
    #[cfg(debug_assertions)]
    POOL_WRITES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    write_pool(r, hi, old_hw);
    Ok(changed)
}

#[cfg(debug_assertions)]
static POOL_WRITES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(debug_assertions)]
static RECORDS_READ: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Rewrites of the grant pool since process start; compiled only under
/// `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn pool_writes() -> usize {
    POOL_WRITES.load(core::sync::atomic::Ordering::Relaxed)
}

/// Grant records the compare and the rewrite read (or moved, in a sort) since
/// process start; compiled only under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn records_read() -> usize {
    RECORDS_READ.load(core::sync::atomic::Ordering::Relaxed)
}

/// Whether the walk gave every slot of R the list the pool holds for it. The
/// records of R's slots are compared in one pass with the slots; a record left
/// over belongs to no slot of R, so a list changed.
fn lists_kept(r: &mut Refresh<'_, '_, '_>, hi: usize, hw: usize) -> Result<bool, DeriveError> {
    let words = r.work.sets.get(..hi.div_ceil(32)).unwrap_or(&[]);
    // A walk that recorded nothing leaves a slot's list only if it had none.
    if len(r.work.grants) == 0 {
        return Ok(derive::members(words).all(|si| grants_at(r.parts.chars, si).1 == 0));
    }
    sort(r.work.grants)?;
    let mut at = 0;
    for si in derive::members(words) {
        let (head, count) = grants_at(r.parts.chars, si);
        let run = take_run(r.work.grants, &mut at, si);
        if usize::from(count) != run.len()
            || !unchanged(r.parts.chars_spill, run, (hw, head, count))
        {
            return Ok(false);
        }
    }
    Ok(at == len(r.work.grants))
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
/// whether any list moved, and the chain entries the pool will need. The
/// records are sorted.
fn account(r: &mut Refresh<'_, '_, '_>, hi: usize, old_hw: usize) -> (bool, usize) {
    let (mut changed, mut used, mut at) = (false, 0usize, 0);
    for si in 0..hi {
        let run = take_run(r.work.grants, &mut at, si);
        used += Runs(run).count();
        if !derive::has(r.work.sets, si) {
            continue;
        }
        let (head, count) = grants_at(r.parts.chars, si);
        let same = usize::from(count) == run.len().min(u8::MAX as usize)
            && unchanged(r.parts.chars_spill, run, (old_hw, head, count));
        if !same {
            changed = true;
            bump(r, si);
        }
    }
    (changed, used)
}

/// Writes the chains in ascending slot order and every slot's head and count.
/// Every byte past the new high-water mark goes back to zero, so a pool that
/// just emptied is all zero again. The records are sorted.
fn write_pool(r: &mut Refresh<'_, '_, '_>, hi: usize, old_hw: usize) {
    let (mut at, mut next) = (0, 1usize);
    for si in 0..hi {
        let run = take_run(r.work.grants, &mut at, si);
        let head = if run.is_empty() { 0 } else { next as u16 };
        let count = run.len().min(u8::MAX as usize) as u8;
        let (old_head, old_count) = grants_at(r.parts.chars, si);
        if old_head != head || old_count != count {
            let mut e = entry_at(r.parts.chars, si);
            e.spill = head;
            e.granted = count;
            put_entry(r.parts.chars, si, &e);
        }
        next = write_chain(r.parts.chars_spill, run, next);
    }
    let hw = if next > 1 { next } else { 0 };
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

/// Writes one slot's records from entry `at` on, one entry for each run of at
/// most six of one kind, and returns the id of the next free entry.
fn write_chain(spill: &mut [u8], run: &[u32], mut at: usize) -> usize {
    let mut runs = Runs(run).peekable();
    while let Some((kind, items, take)) = runs.next() {
        let next = if runs.peek().is_some() {
            (at + 1) as u16
        } else {
            0
        };
        if let Some(e) = spill.get_mut(ENTRY * at..ENTRY * at + ENTRY) {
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

/// The entries of a slot's records: runs of at most [`ITEMS`] grants of one
/// kind, in walk order.
struct Runs<'a>(&'a [u32]);

impl Iterator for Runs<'_> {
    type Item = (u8, [u16; ITEMS], usize);

    fn next(&mut self) -> Option<Self::Item> {
        let &first = self.0.first()?;
        let kind = kind_of(first);
        let (n, rest) = {
            let n = self
                .0
                .iter()
                .take(ITEMS)
                .take_while(|&&x| kind_of(x) == kind)
                .count();
            self.0.split_at(n)
        };
        let mut items = [0u16; ITEMS];
        for (d, &x) in items.iter_mut().zip(n) {
            *d = x as u16;
        }
        let taken = n.len();
        self.0 = rest;
        Some((kind, items, taken))
    }
}

/// Whether `slot`'s committed chain and the walk's records for it (`run`) hold
/// the same routines in the same order. `(hw, head, count)` describes the
/// chain: the pool's high-water mark, its head and its count.
fn unchanged(b: &[u8], run: &[u32], (hw, head, count): (usize, u16, u8)) -> bool {
    let chain = Chain {
        b,
        cur: usize::from(head),
        next: 0,
        left: usize::from(count),
        i: 0,
        k: 0,
        kind: 0,
        hw,
    };
    chain.eq(run.iter().map(|&x| (kind_of(x), x as u16)))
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
