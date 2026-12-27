//! `gx-state::fork`: a fork that copies live bytes only (P11).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md) ("Store
//! slab fork"); module map addition in 14. Its home is `gx-search`'s slab
//! fork; it lives here until `gx-search` takes it, since it names every
//! store and `derived` region.
//!
//! [`n4::fork`] and [`n8::fork`] copy every region of the store and
//! `derived` except the dead bytes named below: the mark buffer past its head
//! (`MarkBuffer::fork_from`), control-stack bytes at or above both stores'
//! `used` (zero in both, D7), and the regions of views not built yet
//! (`mana_potential`, `cast_cand`, `seat_view`: zero in every `derived`),
//! except the first `3 x N x (S/8 + 8) + 3 x S + (S/8 + 8)` bytes of `mana_potential`, which hold the
//! activation sets and face-down permanent set (gx-view `act_sets`) and are copied,
//! and the `2 x N` four-byte per-seat key words of `SeatSupply` (past `ACT_SETS`
//! in `mana_potential`) and `ListingMemo` (in `cast_cand`), which fork clears to
//! zero so a reused buffer never reads a memo entry from an earlier world
//! (05 "Incremental behaviour").
//! `derived`'s `ce_entries`, `ce_orders` and `chars_spill` are copied to what
//! their own headers count ([`ce_bytes`], `CE_ORDERS_LIVE`, [`spill_bytes`]; each
//! doc names the writers that keep the rest zero), and `ce_members`, which
//! nothing writes, is skipped like the unbuilt views. The entry rows of
//! `repl_index` and `trig_index` are copied below the highest live bit of the
//! larger of both buffers ([`live_rows`]; the rest of each region, its sets,
//! buckets and links, whole). `sba_cand` and `generations` stay whole: their
//! rows hold no count, so a bound would need a proof of every form of every
//! rebuild.
//! A const assert holds that the copied and skipped regions sum to each
//! record's size, so a new region cannot be missed silently.
//!
//! [`n4::copy_store`] and [`n8::copy_store`] are that copy for the store
//! alone (no `derived`): a restore, a checkpoint image or any other copy of
//! one store into another pays for the live bytes, not the capacity.
//!
//! The slot-sized regions are copied up to a slot high-water mark only (01
//! "Slot high-water mark"; 14 "Capacity fixed, cost follows use"): the
//! store's slots, facts words and free bitmap up to the larger of both
//! stores' marks, and `derived`'s `chars` entries, slot dirty masks and slot
//! summaries up to the larger of both `derived` marks. Each buffer keeps
//! every slot-indexed byte at or past its own mark as in `ZERO` (a never-used
//! free slot, a never-marked `derived` row), so the bytes past both marks
//! already agree and the fork equals a whole copy byte for byte, as the
//! frames past both `used` do.
//!
//! The store's pools of rows are copied the same way, up to the row each
//! one's own free mask names as in use ([`extent`]), and the three regions
//! whose dense prefix a count names: the zone order below the zone headers'
//! total, and the two combat tables below the counts in the combat header.
//! Each of them writes a row back to the record's `ZERO` (a free zone-order
//! entry to `END`, a free slot's bit set, a free counter spill cell to
//! `FREE_CELL`) on every free path, so every row at or past the mark already
//! holds those bytes in both buffers.

macro_rules! copy {
    ($d:expr, $s:expr; $($f:ident),* $(,)?) => { $( $d.$f = $s.$f; )* };
}
macro_rules! sum {
    ($r:ty; $($f:ident),* $(,)?) => { 0 $( + size(|x: &$r| &x.$f) )* };
}
macro_rules! eq {
    ($a:expr, $b:expr; $($f:ident),* $(,)?) => { true $( && $a.$f == $b.$f )* };
}
macro_rules! store_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)*
            header, cmd_damage, zones,
            lki_free, lki_spill_pool, control, turn_plan,
            pending_free, delayed_free, trig_free, shields_free, ce_free,
            locked_free, combat, targets_free, counter_free,
            choices_free, links_free, patches_free, piles_free, stickers_free,
        )
    };
}
/// Per-seat arrays of the store: copied up to 2 when both buffers are two-seat
/// games inside a larger layout, else whole.
macro_rules! store_seat_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)* seats, seat_facts, history,)
    };
}
/// Store padding rows: always zero in every valid store, skipped on fork.
macro_rules! store_pad_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)* pad_slots, pad_order, pad_control, pad_end,)
    };
}
macro_rules! derived_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)* generations,)
    };
}
/// `derived` padding rows: always zero in every valid `derived`, skipped on fork.
macro_rules! derived_pad_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)* pad_repl, pad_trig, pad_sba,)
    };
}
/// `derived`'s regions copied to a count the region itself holds ([`ce_bytes`],
/// [`spill_bytes`], `CE_ORDERS_LIVE`).
macro_rules! counted_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)* chars_spill, ce_entries, ce_orders,)
    };
}
/// The store's pools of rows, each with the free mask its mark comes from.
/// The rows are copied to the mark; the mask itself is copied whole with the
/// rest of [`store_fields!`].
macro_rules! store_pools {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)*
            (lki, lki_free), (pending, pending_free), (delayed, delayed_free),
            (trig_records, trig_free), (shields, shields_free), (ce, ce_free),
            (locked, locked_free), (targets, targets_free), (counter_spill, counter_free),
            (choices, choices_free), (links, links_free), (patches, patches_free),
            (piles, piles_free), (stickers, stickers_free),
        )
    };
}
/// The store's regions copied to a count the region itself holds: the zone
/// order (the zone headers' total), the two combat tables (the combat
/// header's counts) and `lki_spill` (`lki_spill_pool.high`).
macro_rules! extent_fields {
    ($mac:ident!($($pre:tt)*)) => {
        $mac!($($pre)* free, order, combatants, block_pairs, lki_spill,)
    };
}
macro_rules! pool_eq {
    ($a:expr, $b:expr; $(($rows:ident, $mask:ident)),* $(,)?) => { true $( && $a.$rows == $b.$rows )* };
}
macro_rules! pool_size {
    ($r:ty; $(($rows:ident, $mask:ident)),* $(,)?) => { 0 $( + size(|x: &$r| &x.$rows) )* };
}
macro_rules! pool_copy {
    ($d:expr, $s:expr; $(($rows:ident, $mask:ident)),* $(,)?) => {
        $(
            let n = extent_pair(&$s.$mask, &$d.$mask, $s.$rows.len());
            if n != 0 {
                copy_rows(&mut $d.$rows, &$s.$rows, n);
            }
        )*
    };
}

/// 64-slot words covering slots `0..h`.
const fn words(h: usize) -> usize {
    h.div_ceil(64)
}

/// Size of the field `f` reads.
const fn size<R, T>(_: fn(&R) -> &T) -> usize {
    core::mem::size_of::<T>()
}

/// Byte of `ce_orders` holding the entry count, a little-endian u16 (mirrors
/// gx-view `ce::head::COUNT`; `ce::count_raw`).
pub const CE_COUNT_AT: usize = 0;
/// Bytes of one `ce_entries` row (mirrors gx-view `CeEntry::SIZE`).
pub const CE_ENTRY_BYTES: usize = 32;
/// First byte of `ce_orders`' bitmaps, after the header (mirrors gx-view
/// `ce::head::DELTA`); the delta, added and reach-source sets of S/8 bytes
/// each follow, and nothing is written past them (`ce::head::reach_src_at`).
pub const CE_BITMAPS_AT: usize = 16;
/// The view number of `ce` in the fresh word (mirrors gx-view `ViewId::Ce`).
pub const CE_VIEW: usize = 0;
/// The view number of `trig_index` (mirrors gx-view `ViewId::TrigIndex`).
pub const TRIG_VIEW: usize = 2;
/// The view number of `repl_index` (mirrors gx-view `ViewId::ReplIndex`).
pub const REPL_VIEW: usize = 3;
/// The view number of `sba_cand` (mirrors gx-view `ViewId::SbaCand`).
pub const SBA_VIEW: usize = 4;
/// Bytes of one `chars_spill` entry (mirrors gx-view `chars::granted::ENTRY`).
pub const SPILL_ENTRY_BYTES: usize = 16;
/// Byte of `chars_spill` holding the pool's high-water mark, a little-endian
/// u16: one past the last used entry (mirrors `chars::granted::high_water`).
pub const SPILL_HIGH_AT: usize = 0;

/// The byte of the store's combat header holding the combatant count
/// (10-combat-header.toml), read before the header is copied.
const COMBAT_ROWS: usize =
    core::mem::offset_of!(crate::store::d10_combat::CombatHeader, n_combatants);
/// The byte of the store's combat header holding the block-pair count.
const COMBAT_PAIRS: usize = core::mem::offset_of!(crate::store::d10_combat::CombatHeader, n_pairs);

/// The highest row in use plus one, from a pool's free mask (one bit a row,
/// set = free): 0 when every row is free. The bits past `rows` in the last
/// word are not rows, so they read as free. That is the mark a bounded copy
/// of the pool's rows stops at: every row at or past it holds the record's
/// `ZERO` in both buffers.
#[inline]
pub fn extent(mask: &[u32], rows: usize) -> usize {
    for w in (0..rows.div_ceil(32).min(mask.len())).rev() {
        let left = rows - w * 32;
        let keep = if left >= 32 {
            u32::MAX
        } else {
            (1u32 << left) - 1
        };
        let used = !mask.get(w).copied().unwrap_or(0) & keep;
        if used != 0 {
            return w * 32 + (32 - used.leading_zeros() as usize);
        }
    }
    0
}

/// `extent(a, rows).max(extent(b, rows))` in one pass over both free masks.
#[inline]
fn extent_pair(a: &[u32], b: &[u32], rows: usize) -> usize {
    let n = rows.div_ceil(32).min(a.len()).min(b.len());
    for w in (0..n).rev() {
        let left = rows - w * 32;
        let keep = if left >= 32 {
            u32::MAX
        } else {
            (1u32 << left) - 1
        };
        let used = !(a.get(w).copied().unwrap_or(0) & b.get(w).copied().unwrap_or(0)) & keep;
        if used != 0 {
            return w * 32 + (32 - used.leading_zeros() as usize);
        }
    }
    0
}

/// Copies the first `n` rows of `from` into `to`: the bounded copy one pool,
/// table or slot region pays, in place of the whole region.
#[inline]
fn copy_rows<T: Copy>(to: &mut [T], from: &[T], n: usize) {
    if n == 0 {
        return;
    }
    if let (Some(t), Some(f)) = (to.get_mut(..n), from.get(..n)) {
        t.copy_from_slice(f);
    }
}

/// The count at byte `at` of a combat header, as rows of a table of `rows`.
fn combat_count(header: &[u8], at: usize, rows: usize) -> usize {
    header
        .get(at..at + 2)
        .and_then(|b| <[u8; 2]>::try_from(b).ok())
        .map_or(rows, |b| usize::from(u16::from_le_bytes(b)).min(rows))
}

/// A little-endian u16 at `at`, 0 past the end.
fn u16_at(b: &[u8], at: usize) -> usize {
    b.get(at..at + 2)
        .and_then(|b| <[u8; 2]>::try_from(b).ok())
        .map_or(0, |b| usize::from(u16::from_le_bytes(b)))
}

/// A little-endian u32 at `at`, 0 past the end.
fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(0, u32::from_le_bytes)
}

/// A little-endian u64 at `at`, 0 past the end.
fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8)
        .and_then(|b| <[u8; 8]>::try_from(b).ok())
        .map_or(0, u64::from_le_bytes)
}

/// A little-endian u128 at `at`, 0 past the end.
fn u128_at(b: &[u8], at: usize) -> u128 {
    b.get(at..at + 16)
        .and_then(|b| <[u8; 16]>::try_from(b).ok())
        .map_or(0, u128::from_le_bytes)
}

/// Whether view `view` owes a rebuild in `generations` (`DerivedRegions::rebuild_owed`).
fn view_owed(generations: &[u8], view: usize) -> bool {
    let at = 4 * (64 + crate::event::emit::FRESH_WORD);
    generations
        .get(at..at + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .is_none_or(|b| u32::from_le_bytes(b) & (0x100 << view) != 0)
}

/// Whether `ce` owes a rebuild in `generations` (`DerivedRegions::rebuild_owed`):
/// a refresh that failed may have half written `ce_entries` past its count.
fn ce_owed(generations: &[u8]) -> bool {
    view_owed(generations, CE_VIEW)
}

#[inline]
fn copy_slice(to: &mut [u8], from: &[u8], a: usize, b: usize) {
    if let (Some(t), Some(f)) = (to.get_mut(a..b), from.get(a..b)) {
        t.copy_from_slice(f);
    }
}

#[inline(always)]
fn copy_head<const N: usize>(t: &mut [u8], f: &[u8]) {
    if let (Some(d), Some(s)) = (t.first_chunk_mut::<N>(), f.first_chunk::<N>()) {
        *d = *s;
    }
}

#[inline(always)]
fn copy_tail<const N: usize>(t: &mut [u8], f: &[u8]) {
    if let (Some(d), Some(s)) = (t.last_chunk_mut::<N>(), f.last_chunk::<N>()) {
        *d = *s;
    }
}

/// Specialized inline small-bucket copy for [`copy_index_buckets`]: typical
/// live row counts span 1..=16 bytes, so fixed-size chunk copies lower to
/// direct register moves instead of per-bucket `memmove` calls.
#[inline(always)]
fn copy_small(to: &mut [u8], from: &[u8], a: usize, len: usize) {
    let b = a + len;
    let (Some(t), Some(f)) = (to.get_mut(a..b), from.get(a..b)) else {
        return;
    };
    match len {
        1 => copy_head::<1>(t, f),
        2 => copy_head::<2>(t, f),
        3 => copy_head::<3>(t, f),
        4 => copy_head::<4>(t, f),
        5..=7 => {
            copy_head::<4>(t, f);
            copy_tail::<4>(t, f);
        }
        8 => copy_head::<8>(t, f),
        9..=15 => {
            copy_head::<8>(t, f);
            copy_tail::<8>(t, f);
        }
        16 => copy_head::<16>(t, f),
        _ => t.copy_from_slice(f),
    }
}

/// Copies the non-empty event buckets of an index up to `live_bytes`.
#[inline(always)]
fn copy_index_buckets(
    dd: &mut [u8],
    d: &[u8],
    mut kinds: u128,
    zq: u16,
    (buckets_at, set_bytes, live_bytes): (usize, usize, usize),
) {
    while kinds != 0 {
        let k = kinds.trailing_zeros() as usize;
        kinds &= kinds - 1;
        let base = crate::zone::pick(&crate::event::bucket::BASE, k, crate::event::bucket::NONE);
        if base == crate::event::bucket::NONE {
            continue;
        }
        if k == crate::event::EventKind::ZoneMove as usize {
            let mut m = zq;
            while m != 0 {
                let c = m.trailing_zeros() as usize;
                m &= m - 1;
                if c < crate::zone::ZoneClass::COUNT {
                    let at = buckets_at + (usize::from(base) + c) * set_bytes;
                    copy_small(dd, d, at, live_bytes);
                }
            }
        } else {
            let at = buckets_at + usize::from(base) * set_bytes;
            copy_small(dd, d, at, live_bytes);
        }
    }
}

/// Sparse copy of `repl_index` or `trig_index`: copies entry rows up to
/// `max(live_rows)`, only the non-empty buckets named by `kinds(d) | kinds(dd)`,
/// and `by_object`/`next` bounded to `hi`/`live_rows` when both buffers share
/// the same sentinel (`0xFF` built or `0x00` zero). Falls back to full copy if
/// either buffer owes a rebuild of that view.
fn copy_index(
    dd: &mut [u8],
    d: &[u8],
    (dd_gen, d_gen): (&[u8], &[u8]),
    (e, s, hi): (usize, usize, usize),
    (view, is_trig): (usize, bool),
) {
    if view_owed(d_gen, view) || view_owed(dd_gen, view) {
        dd.copy_from_slice(d);
        return;
    }
    let live_at = INDEX_ENTRY_BYTES * e;
    let set_bytes = e / 8;
    let buckets_at = live_at + set_bytes;
    let kinds_at = buckets_at + crate::event::bucket::MAX * set_bytes;
    // `repl_index` has `kinds (16) + zq (2) + cant_lose (1)`; `trig_index` has `kinds (16) + zq (2)`.
    let by_obj_at = kinds_at + 16 + 2 + usize::from(!is_trig);
    let next_at = by_obj_at + 2 * s;
    let tail_at = next_at + 2 * e;

    let n_rows = live_rows_pair(d, dd, live_at, e);
    let live_bytes = n_rows.div_ceil(8);
    if n_rows != 0 {
        copy_slice(dd, d, 0, INDEX_ENTRY_BYTES * n_rows);
        copy_slice(dd, d, live_at, live_at + live_bytes);
    }

    let kinds = u128_at(d, kinds_at) | u128_at(dd, kinds_at);
    if kinds != 0 && live_bytes != 0 {
        let zq = (u16_at(d, kinds_at + 16) | u16_at(dd, kinds_at + 16)) as u16;
        copy_index_buckets(dd, d, kinds, zq, (buckets_at, set_bytes, live_bytes));
    }
    if !is_trig {
        // `repl_index` stores `REPL_KEPT` kept sets (`sources`, the yard-grant
        // summary and `counts`) at the top of the bucket array
        // (`bucket::MAX - REPL_KEPT .. bucket::MAX`).
        let kept_at = buckets_at + (crate::event::bucket::MAX - REPL_KEPT) * set_bytes;
        copy_slice(dd, d, kept_at, kinds_at);
    }
    copy_slice(dd, d, kinds_at, by_obj_at);

    if d.get(next_at - 1) != dd.get(next_at - 1) {
        copy_slice(dd, d, by_obj_at, next_at);
    } else if n_rows != 0 {
        copy_slice(dd, d, by_obj_at, by_obj_at + 2 * hi);
    }
    if d.get(tail_at - 1) != dd.get(tail_at - 1) {
        copy_slice(dd, d, next_at, tail_at);
    } else if n_rows != 0 {
        copy_slice(dd, d, next_at, next_at + 2 * n_rows);
    }
    if tail_at < d.len() {
        copy_slice(dd, d, tail_at, d.len());
    }
}

/// Sparse copy of `sba_cand`: copies the 4-byte `summary`, only the 24 object
/// check sets whose bit is set in `(summary(d) | summary(dd)) & 0x00FF_FFFF`,
/// the 6 seat bytes, the legend groups only when non-empty in either buffer,
/// and the trailing 4-byte `follow_seen` stamp.
fn copy_sba_cand(dd: &mut [u8], d: &[u8], dd_gen: &[u8], d_gen: &[u8], s: usize) {
    if view_owed(d_gen, SBA_VIEW) || view_owed(dd_gen, SBA_VIEW) {
        dd.copy_from_slice(d);
        return;
    }
    let set_bytes = s / 8;
    let tail_at = 4 + 24 * set_bytes;
    let groups_at = tail_at + 6;
    let follow_at = groups_at + 4 * set_bytes;
    let mut sum = (u32_at(d, 0) | u32_at(dd, 0)) & 0x00FF_FFFF;
    copy_slice(dd, d, 0, 4);
    while sum != 0 {
        let c = sum.trailing_zeros() as usize;
        sum &= sum - 1;
        let at = 4 + c * set_bytes;
        copy_slice(dd, d, at, at + set_bytes);
    }
    if u32_at(d, groups_at) != 0 || u32_at(dd, groups_at) != 0 {
        copy_slice(dd, d, tail_at, d.len());
    } else {
        copy_slice(dd, d, tail_at, groups_at);
        copy_slice(dd, d, follow_at, d.len());
    }
}

/// Bounded copy of `mana_potential[..ACT_SETS]`: copies the `3 * n` word masks,
/// only the active prefix of each `S/8`-byte set named by `mask(d) | mask(dd)`,
/// the `3 * dh` per-slot ability masks, and the face-down set only when non-empty.
fn copy_act_sets(
    dd: &mut [u8],
    d: &[u8],
    (dd_gen, d_gen): (&[u8], &[u8]),
    (n, s, dh): (usize, usize, usize),
    act_sets: usize,
) {
    if view_owed(d_gen, SBA_VIEW) || view_owed(dd_gen, SBA_VIEW) {
        copy_slice(dd, d, 0, act_sets);
        return;
    }
    let n_sets = 3 * n;
    let masks_len = n_sets * 8;
    let set_bytes = s / 8;
    let sets_at = masks_len;
    let ab_at = sets_at + n_sets * set_bytes;
    let fd_mask_at = ab_at + 3 * s;

    for i in 0..n_sets {
        let m = u64_at(d, 8 * i) | u64_at(dd, 8 * i);
        if m != 0 {
            let words = 64 - m.leading_zeros() as usize;
            let bytes = (words * 4).min(set_bytes);
            let at = sets_at + i * set_bytes;
            copy_slice(dd, d, at, at + bytes);
        }
    }
    copy_slice(dd, d, 0, masks_len);
    copy_slice(dd, d, ab_at, ab_at + 3 * dh);
    let fd_m = u64_at(d, fd_mask_at) | u64_at(dd, fd_mask_at);
    copy_slice(dd, d, fd_mask_at, fd_mask_at + 8);
    if fd_m != 0 {
        let words = 64 - fd_m.leading_zeros() as usize;
        let bytes = (words * 4).min(set_bytes);
        let at = fd_mask_at + 8;
        copy_slice(dd, d, at, at + bytes);
    }
}

/// Zeroes the `2 * n` per-seat key words of `SeatSupply` (past `act_sets` in
/// `mana_potential`) and `ListingMemo` (in `cast_cand`) so a forked buffer
/// never hits a cached entry from a previous world (05 "Incremental behaviour").
#[inline]
fn clear_memo_keys(mana: &mut [u8], cast: &mut [u8], act_sets: usize, n: usize) {
    use crate::store::d05_cast_resolve::{ListingMemo, SeatSupply};
    for seat in 0..n {
        let m_at = act_sets + seat * SeatSupply::SIZE;
        if let Some(k) = mana.get_mut(m_at..m_at + 4) {
            k.fill(0);
        }
        let c_at = seat * ListingMemo::SIZE;
        if let Some(k) = cast.get_mut(c_at..c_at + 4) {
            k.fill(0);
        }
    }
}

/// The bytes of `ce_entries` a fork copies: every row below the larger of the
/// two buffers' entry counts (`ce_orders`' header), or the whole region when
/// either buffer owes a `ce` rebuild.
///
/// Every row at or past a buffer's count is zero, on every path that writes
/// the region (`gx-view` `ce.rs`, `rebuild`, its only writer outside tests): a
/// full refresh zero-fills `n..len`, a side build moves the new list down and
/// zero-fills `n..old_n + n`, a build over the old list zero-fills `n..max(old_n,
/// n)`, and a refresh that fails (`Capacity`, `build`'s only error) is the one
/// path that leaves half written rows past the count, and it owes the rebuild
/// (`derive.rs`, `refresh_closure`) that the next refresh makes whole.
fn ce_bytes(d: (&[u8], &[u8]), dd: (&[u8], &[u8]), len: usize) -> usize {
    if ce_owed(d.1) || ce_owed(dd.1) {
        return len;
    }
    let n = u16_at(d.0, CE_COUNT_AT).max(u16_at(dd.0, CE_COUNT_AT));
    n.saturating_mul(CE_ENTRY_BYTES).min(len)
}

/// The bytes of `chars_spill` a fork copies: the entries below the larger of
/// the two pools' high-water marks (the header is entry 0, so it is inside).
///
/// `write_pool` (gx-view `chars/granted.rs`, the only writer of the region
/// outside tests) writes entries below the new mark and zero-fills `new..old`
/// before it stores the header, and `commit` checks capacity before any byte
/// moves, so every byte at or past the mark is zero.
fn spill_bytes(d: &[u8], dd: &[u8], len: usize) -> usize {
    let n = u16_at(d, SPILL_HIGH_AT).max(u16_at(dd, SPILL_HIGH_AT));
    n.saturating_mul(SPILL_ENTRY_BYTES).min(len)
}

/// Bucket sets at the top of `repl_index`'s bucket array that hold kept words
/// (mirrors gx-view `repl_index::build::KEPT`, which asserts equality).
pub const REPL_KEPT: usize = 6;

/// Bytes of one entry row of `repl_index` and of `trig_index` (mirrors gx-view
/// `ReplEntry::SIZE`, `TrigEntry::SIZE`; the layout asserts below hold both).
pub const INDEX_ENTRY_BYTES: usize = 16;

/// One past the highest set bit of the E-bit `live` sets of `a` and `b` at
/// byte `at`: the entry rows a fork of the index copies.
///
/// Both indexes write an entry row only with its live bit (`add` writes the
/// row, then sets the bit; a failed `add` writes neither), and zero a row
/// whenever they clear its bit (`repl_index` `clear`; a full rebuild zero-fills
/// the region first), so every row at or past this mark is zero.
#[inline]
fn live_rows_pair(a: &[u8], b: &[u8], at: usize, e: usize) -> usize {
    let bytes = e / 8;
    let sa = a.get(at..at + bytes).unwrap_or(&[]);
    let sb = b.get(at..at + bytes).unwrap_or(&[]);
    let (ca, ra) = sa.as_chunks::<8>();
    let (cb, rb) = sb.as_chunks::<8>();
    if !ra.is_empty() && ra.len() == rb.len() {
        let mut v = 0u64;
        for (i, (&xa, &xb)) in ra.iter().zip(rb).enumerate() {
            v |= u64::from(xa | xb) << (8 * i);
        }
        if v != 0 {
            return (ca.len() * 64 + 64 - v.leading_zeros() as usize).min(e);
        }
    }
    for (w, (xa, xb)) in ca.iter().zip(cb).enumerate().rev() {
        let v = u64::from_le_bytes(*xa) | u64::from_le_bytes(*xb);
        if v != 0 {
            return (w * 64 + 64 - v.leading_zeros() as usize).min(e);
        }
    }
    0
}

macro_rules! layout {
    ($m:ident) => {
        /// The fork of this layout.
        pub mod $m {
            use super::{
                CE_BITMAPS_AT, COMBAT_PAIRS, COMBAT_ROWS, INDEX_ENTRY_BYTES, REPL_VIEW,
                TRIG_VIEW, ce_bytes, clear_memo_keys, combat_count, copy_act_sets, copy_index,
                copy_rows, copy_sba_cand, extent_pair, size, spill_bytes, words,
            };
            use crate::store::$m::{Derived, N, S, Store};
            use crate::zone;
            use crate::store::d06_layers::ChEntry;

            /// Entries of `repl_index` (gx-view `repl_index` E = S / 4).
            const REPL_E: usize = S / 4;
            /// Entries of `trig_index` (gx-view `trig_index` E = S / 2).
            const TRIG_E: usize = S / 2;

            /// Bytes of `mana_potential` the activation sets and face-down set
            /// use (gx-view `act_sets::bytes`).
            const ACT_SETS: usize = 3 * N * (S / 8 + 8) + 3 * S + (S / 8 + 8);

            /// Bytes of `ce_orders` in use: the header and its three S-bit
            /// sets (gx-view `ce::head::reach_src_at(S) + S / 8`). Nothing
            /// writes past them (`ce.rs`, `delta.rs`), the rest of the region
            /// is zero in every `derived`.
            pub const CE_ORDERS_LIVE: usize = CE_BITMAPS_AT + 3 * (S / 8);

            // Every region is copied whole, copied to a mark, or named as
            // skipped (frames, mark buffer; the three unbuilt views), and each
            // is in exactly one of those lists: a region in two of them, or in
            // none, fails the sum.
            const _: () = assert!(
                store_fields!(sum!(Store;))
                    + store_seat_fields!(sum!(Store;))
                    + store_pad_fields!(sum!(Store;))
                    + store_pools!(pool_size!(Store;))
                    + extent_fields!(sum!(Store;))
                    + size(|x: &Store| &x.slots)
                    + size(|x: &Store| &x.facts)
                    + size(|x: &Store| &x.frames)
                    + size(|x: &Store| &x.mark_buffer)
                    == core::mem::size_of::<Store>()
            );
            const _: () = assert!(
                derived_fields!(sum!(Derived;))
                    + derived_pad_fields!(sum!(Derived;))
                    + size(|x: &Derived| &x.repl_index)
                    + size(|x: &Derived| &x.trig_index)
                    + size(|x: &Derived| &x.sba_cand)
                    + counted_fields!(sum!(Derived;))
                    + size(|x: &Derived| &x.ce_members)
                    + size(|x: &Derived| &x.dirty)
                    + size(|x: &Derived| &x.slot_marks)
                    + size(|x: &Derived| &x.chars)
                    + size(|x: &Derived| &x.mana_potential)
                    + size(|x: &Derived| &x.cast_cand)
                    + size(|x: &Derived| &x.seat_view)
                    == core::mem::size_of::<Derived>()
            );
            const _: () = assert!(
                INDEX_ENTRY_BYTES == crate::store::d07_replacement::ReplEntry::SIZE
                    && INDEX_ENTRY_BYTES == crate::store::d08_triggers::TrigEntry::SIZE
            );
            // The combat header holds both counts the tables are copied to.
            const _: () = assert!(
                COMBAT_PAIRS + 2 <= size(|x: &Store| &x.combat)
            );
            // Both per-seat memo tables fit their reserved regions.
            const _: () = assert!(
                ACT_SETS + N * crate::store::d05_cast_resolve::SeatSupply::SIZE
                    <= size(|x: &Derived| &x.mana_potential)
            );
            const _: () = assert!(
                N * crate::store::d05_cast_resolve::ListingMemo::SIZE
                    <= size(|x: &Derived| &x.cast_cand)
            );

            /// Copies `g`'s live store bytes into `dg`: the frames below
            /// both `used` lines, the mark buffer below its head, the slots,
            /// facts words and free bitmap up to both slot marks, the pools'
            /// rows to their own marks, the zone order below both totals, the
            /// two combat tables below both counts, and every other region
            /// whole. The bytes it leaves are dead in both buffers (each
            /// buffer keeps them as in `ZERO`), so afterwards `dg` equals a
            /// whole copy of `g` byte for byte. Both must be valid stores, as
            /// every buffer that held a game or `ZERO` is.
            ///
            /// This is a store's live copy on its own (14 "Store slab
            /// fork": a restore or a checkpoint image pays for its live
            /// bytes, not its capacity).
            pub fn copy_store(g: &Store, dg: &mut Store) {
                let used = usize::from(g.control.used.max(dg.control.used));
                if let (Some(to), Some(from)) = (dg.frames.get_mut(..used), g.frames.get(..used)) {
                    to.copy_from_slice(from);
                }
                dg.mark_buffer.fork_from(&g.mark_buffer);
                // Slots up to both marks (read before the header is copied).
                let hi = usize::from(g.header.slot_high.max(dg.header.slot_high)).min(S);
                copy_rows(&mut dg.slots, &g.slots, hi);
                // The facts words and the free bitmap with them: zero past the
                // mark in both, and a bit past the mark is set (a never-used
                // slot is free).
                copy_rows(&mut dg.facts, &g.facts, hi);
                copy_rows(&mut dg.free, &g.free, hi.div_ceil(32));
                // The zone order below both totals: an entry past the total is
                // `END` in both.
                let on = zone::used(&g.zones).max(zone::used(&dg.zones)).min(S);
                copy_rows(&mut dg.order, &g.order, on);
                // The combat tables below both counts in the combat header,
                // read before the header is copied: a row past the count is
                // `ZERO` or a left row in both.
                let rows = combat_count(&g.combat, COMBAT_ROWS, g.combatants.len());
                let rows = rows.max(combat_count(&dg.combat, COMBAT_ROWS, dg.combatants.len()));
                copy_rows(&mut dg.combatants, &g.combatants, rows);
                // And the left rows at its end, from the first of either store.
                let left = crate::event::emit::left_rows;
                let left = left(&g.combatants).max(left(&dg.combatants));
                let first = g.combatants.len() - left;
                if let (Some(to), Some(from)) =
                    (dg.combatants.get_mut(first..), g.combatants.get(first..))
                {
                    to.copy_from_slice(from);
                }
                let pairs = combat_count(&g.combat, COMBAT_PAIRS, g.block_pairs.len());
                let pairs = pairs.max(combat_count(&dg.combat, COMBAT_PAIRS, dg.block_pairs.len()));
                copy_rows(&mut dg.block_pairs, &g.block_pairs, pairs);
                // `lki_spill` up to the larger of both high-water marks (read
                // before `lki_spill_pool` is copied).
                let lki_sp = usize::from(g.lki_spill_pool.high.max(dg.lki_spill_pool.high))
                    .min(g.lki_spill.len());
                copy_rows(&mut dg.lki_spill, &g.lki_spill, lki_sp);
                // The pools' rows to their own marks, read from the free masks
                // before they are copied.
                store_pools!(pool_copy!(dg, g;));
                if N > 2 && g.header.seat_fields[0] == 2 && dg.header.seat_fields[0] == 2 {
                    copy_rows(&mut dg.seats, &g.seats, 2);
                    copy_rows(&mut dg.seat_facts, &g.seat_facts, 2);
                    copy_rows(&mut dg.history, &g.history, 2);
                } else {
                    store_seat_fields!(copy!(dg, g;));
                }
                store_fields!(copy!(dg, g;));
            }

            /// Makes (`dg`, `dd`) a fork of (`g`, `d`): after it, any sequence
            /// of events gives the same live bytes as on a whole copy. `dg`
            /// and `dd` must be a valid store and `derived` (bytes above
            /// `used` zero, unbuilt views zero), as every buffer that held a
            /// game or `ZERO` is.
            pub fn fork(g: &Store, d: &Derived, dg: &mut Store, dd: &mut Derived) {
                let hi = usize::from(g.header.slot_high.max(dg.header.slot_high)).min(S);
                copy_store(g, dg);
                let dh = derived_high(d).max(derived_high(dd)).min(S);
                // The two indexes: sparse buckets by `kinds`, entries up to
                // `live_rows`, and `by_object`/`next` bounded when sentinels match.
                copy_index(
                    &mut dd.repl_index,
                    &d.repl_index,
                    (&dd.generations, &d.generations),
                    (REPL_E, S, hi.max(dh)),
                    (REPL_VIEW, false),
                );
                copy_index(
                    &mut dd.trig_index,
                    &d.trig_index,
                    (&dd.generations, &d.generations),
                    (TRIG_E, S, hi.max(dh)),
                    (TRIG_VIEW, true),
                );
                // `derived`'s slot regions up to both of its marks.
                copy_to(&mut dd.chars, &d.chars, 0, ChEntry::SIZE * dh);
                copy_to(&mut dd.dirty, &d.dirty, 0, 8 * dh);
                copy_to(&mut dd.dirty, &d.dirty, 8 * S, d.dirty.len());
                let sw = 8 * words(dh);
                copy_to(&mut dd.slot_marks, &d.slot_marks, 0, sw);
                for set in 1..6 {
                    copy_to(&mut dd.slot_marks, &d.slot_marks, set * (S / 8), set * (S / 8) + sw);
                }
                // The counted regions, each to the larger of the two counts
                // (read before `generations` is copied).
                let ce = ce_bytes(
                    (&d.ce_orders, &d.generations),
                    (&dd.ce_orders, &dd.generations),
                    d.ce_entries.len(),
                );
                copy_to(&mut dd.ce_entries, &d.ce_entries, 0, ce);
                copy_to(&mut dd.ce_orders, &d.ce_orders, 0, CE_ORDERS_LIVE);
                let sp = spill_bytes(&d.chars_spill, &dd.chars_spill, d.chars_spill.len());
                copy_to(&mut dd.chars_spill, &d.chars_spill, 0, sp);
                copy_sba_cand(&mut dd.sba_cand, &d.sba_cand, &dd.generations, &d.generations, S);
                copy_act_sets(
                    &mut dd.mana_potential,
                    &d.mana_potential,
                    (&dd.generations, &d.generations),
                    (N, S, dh),
                    ACT_SETS,
                );
                clear_memo_keys(&mut dd.mana_potential, &mut dd.cast_cand, ACT_SETS, N);
                derived_fields!(copy!(dd, d;));
            }

            /// `derived`'s slot high-water mark (gx-state `SLOT_HIGH`).
            fn derived_high(d: &Derived) -> usize {
                let at = 4 * (64 + crate::event::emit::SLOT_HIGH);
                d.generations
                    .get(at..at + 4)
                    .and_then(|b| b.try_into().ok())
                    .map_or(S, |b| u32::from_le_bytes(b) as usize)
            }

            fn copy_to(to: &mut [u8], from: &[u8], a: usize, b: usize) {
                if let (Some(t), Some(f)) = (to.get_mut(a..b), from.get(a..b)) {
                    t.copy_from_slice(f);
                }
            }

            /// Whether two `derived` buffers hold the same live bytes: every
            /// region equal except the lazy per-seat memo tails
            /// (`mana_potential[ACT_SETS..]` and `cast_cand`), whose `2 * N`
            /// key words fork clears to zero instead of copying their payloads
            /// (05 "Incremental behaviour").
            pub fn derived_live_eq(a: &Derived, b: &Derived) -> bool {
                derived_fields!(eq!(a, b;))
                    && derived_pad_fields!(eq!(a, b;))
                    && counted_fields!(eq!(a, b;))
                    && a.repl_index == b.repl_index
                    && a.trig_index == b.trig_index
                    && a.sba_cand == b.sba_cand
                    && a.ce_members == b.ce_members
                    && a.dirty == b.dirty
                    && a.slot_marks == b.slot_marks
                    && a.chars == b.chars
                    && a.mana_potential.get(..ACT_SETS) == b.mana_potential.get(..ACT_SETS)
                    && a.seat_view == b.seat_view
            }

            /// Whether two stores hold the same live bytes: every region
            /// equal, the mark buffer compared below its head.
            pub fn live_eq(a: &Store, b: &Store) -> bool {
                store_fields!(eq!(a, b;))
                    && store_seat_fields!(eq!(a, b;))
                    && store_pad_fields!(eq!(a, b;))
                    && store_pools!(pool_eq!(a, b;))
                    && extent_fields!(eq!(a, b;))
                    && a.slots == b.slots
                    && a.facts == b.facts
                    && a.frames == b.frames
                    && a.mark_buffer.live_eq(&b.mark_buffer)
            }
        }
    };
}

layout!(n2);
layout!(n4);
layout!(n8);

#[cfg(test)]
mod small_copy_tests {
    use super::{copy_slice, copy_small};

    #[test]
    fn copy_small_matches_copy_slice_across_lengths_and_offsets() {
        let mut src = [0u8; 96];
        for (i, b) in src.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        for len in [
            0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 16, 17, 24, 32, 64,
        ] {
            for off in [0usize, 1, 3, 7, 16, 31] {
                let mut got = [0xAAu8; 96];
                let mut want = [0xAAu8; 96];
                copy_small(&mut got, &src, off, len);
                copy_slice(&mut want, &src, off, off + len);
                assert_eq!(got, want, "mismatch at off={off} len={len}");
            }
        }
        // Out-of-bounds range is a no-op, matching `copy_slice`.
        let mut got = [0x55u8; 16];
        let mut want = [0x55u8; 16];
        copy_small(&mut got, &src[..16], 12, 8);
        copy_slice(&mut want, &src[..16], 12, 20);
        assert_eq!(got, want);
    }
}
