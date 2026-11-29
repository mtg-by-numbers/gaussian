//! `gx-view::ce`: the continuous effect set (CR 611, 604; 613.8 not built).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Data", "Where
//! effects live"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! One `CeEntry` per layer part of every live continuous effect: each store
//! `CeRecord` (an effect from resolution, CR 611.2) and each part of every
//! static ability whose source is in a zone the static functions in (CR
//! 604.5, 604.6, 611.3). Entries are kept sorted in walk order: layer, CDAs
//! first (613.3), then timestamp (613.7), then effect id and part, so an
//! entry's `order` is its index. The refresh rebuilds from a scan of the
//! store's records and slots; a static has no LKI (604.7, 611.3b): its entry
//! goes with its source.
//!
//! `ce_orders` holds this view's header: the entry count, a changed flag
//! that `chars` consumes (the entry set differs from the one `chars` last
//! walked), and a checksum of the live records (the entries are compared one by one). The `ReadIndex`, member sets,
//! dependency candidates and clusters (613.8) are not built.

mod delta;
pub mod part;
pub mod stamp;

use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, View, ViewId, Work,
};
use delta::{Diff, compare};
use gx_state::event::emit::{ce_flag, ce_scope, dur};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeEntry, CeRecord};
use gx_state::zone::status;
use part::{layer, zone_bit};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::Ce;

/// Store facets `ce` reads per slot (06 "Read-sets and write-sets": `ZONE`,
/// `CE`, and the source's card, controller and stamp), `PHASING`: a
/// phased-out source's statics do not function (CR 702.26b), and
/// `FACE_DOWN`: a face-down permanent has no printed abilities (CR 708.2a).
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::CE
    | facet::CHARS_BASE
    | facet::CONTROLLER
    | facet::TIMESTAMP
    | facet::PHASING
    | facet::FACE_DOWN;

/// Layer parts one `CeRecord` expands to at most (06 "Data": one record, one
/// or more entries).
pub const RECORD_PARTS: u8 = 8;

/// `CeEntry.record` of a static's entry: no store record.
pub const NO_RECORD: u16 = 0xFFFF;

/// `CeEntry.flags` bits (06-ce-entry.toml: cda, locked, granted, full walk,
/// dormant, walk-made), plus `MULTI` in the spare bit.
pub mod flag {
    /// A characteristic-defining ability (613.3).
    pub const CDA: u8 = 1;
    /// Its scope was fixed at resolution (611.2c).
    pub const LOCKED: u8 = 2;
    /// A granted ability's effect. Not built.
    pub const GRANTED: u8 = 4;
    /// Needs every object in its scope walked (06 "full_walk").
    pub const FULL_WALK: u8 = 8;
    /// Its ability was absent before its first layer. Set by the walk only.
    pub const DORMANT: u8 = 16;
    /// A static a copy or text change made this walk. Not built.
    pub const WALK_MADE: u8 = 32;
    /// One part of an effect with several parts (613.6 fixed members).
    pub const MULTI: u8 = 64;
}

/// Header bytes of `ce_orders` this view owns.
pub(crate) mod head {
    pub const COUNT: usize = 0;
    pub const FLAGS: usize = 2;
    pub const SUM: usize = 4;
    /// Bit 0: some entry removes abilities or changes control; bit 1: some
    /// entry changes control (layer 2, [`super::controls`]); bit 2: some
    /// entry is a layer-1a copy (`chars::copies`, CR 613.2a).
    pub const SPECIAL: usize = 8;
    /// Header flag: the entry set changed since `chars` last consumed it.
    pub const CHANGED: u16 = 1;
    /// Header flag: the change is more than static entries added (an entry
    /// went, a record changed, the set was rebuilt from zero), so `chars`
    /// walks every slot. Cleared with `CHANGED`.
    pub const WIDE: u16 = 2;
    /// First byte of the delta set: S bits, the slots the entries added
    /// since `chars` last consumed may reach.
    pub const DELTA: usize = 16;
}

// ---------------------------------------------------------------- codec

/// The entry as its 32 spec bytes (field order is byte order).
pub fn entry_to_bytes(e: &CeEntry) -> [u8; CeEntry::SIZE] {
    let mut b = [0u8; CeEntry::SIZE];
    let mut at = 0;
    let mut put = |x: &[u8]| {
        if let Some(d) = b.get_mut(at..at + x.len()) {
            d.copy_from_slice(x);
        }
        at += x.len();
    };
    put(&e.src.to_le_bytes());
    put(&e.ts.to_le_bytes());
    put(&e.scope.to_le_bytes());
    put(&e.routine.to_le_bytes());
    put(&[e.part, e.layer]);
    put(&e.record.to_le_bytes());
    put(&e.filter.to_le_bytes());
    put(&e.order.to_le_bytes());
    put(&e.value.to_le_bytes());
    put(&[e.flags, e.zones, e.text_map, e.cluster]);
    put(&e.effect.to_le_bytes());
    put(&e.reserve.to_le_bytes());
    b
}

/// The entry from its 32 spec bytes.
pub fn entry_from_bytes(b: &[u8]) -> CeEntry {
    let mut at = 0;
    let mut take = |n: usize| -> u32 {
        let mut v = 0u32;
        for i in 0..n {
            v |= (b.get(at + i).copied().unwrap_or(0) as u32) << (8 * i);
        }
        at += n;
        v
    };
    CeEntry {
        src: take(4),
        ts: take(4),
        scope: take(4),
        routine: take(2) as u16,
        part: take(1) as u8,
        layer: take(1) as u8,
        record: take(2) as u16,
        filter: take(2) as u16,
        order: take(2) as u16,
        value: take(2) as u16 as i16,
        flags: take(1) as u8,
        zones: take(1) as u8,
        text_map: take(1) as u8,
        cluster: take(1) as u8,
        effect: take(2) as u16,
        reserve: take(2) as u16,
    }
}

/// Entry `i`'s layer byte, read in place (the codec's offset 15), without
/// decoding the other 31 bytes.
pub(crate) fn layer_at(entries: &[u8], i: usize) -> u8 {
    entries.get(CeEntry::SIZE * i + 15).copied().unwrap_or(0)
}

/// Entry `i`'s scope and flags, read in place (offsets 8 and 24).
pub(crate) fn scope_flags_at(entries: &[u8], i: usize) -> (u32, u8) {
    let at = CeEntry::SIZE * i;
    (
        u32_at(entries, at + 8),
        entries.get(at + 24).copied().unwrap_or(0),
    )
}

/// Entry `i`'s source ObjRef, read in place (the codec's offset 0).
pub(crate) fn src_at(entries: &[u8], i: usize) -> u32 {
    u32_at(entries, CeEntry::SIZE * i)
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .and_then(|x| <[u8; 2]>::try_from(x).ok())
        .map_or(0, u16::from_le_bytes)
}

fn set_u16(b: &mut [u8], at: usize, v: u16) {
    if let Some(x) = b.get_mut(at..at + 2) {
        x.copy_from_slice(&v.to_le_bytes());
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .and_then(|x| <[u8; 4]>::try_from(x).ok())
        .map_or(0, u32::from_le_bytes)
}

// ---------------------------------------------------------------- read

/// Entries in walk order, from a current `derived` (pull first).
pub fn count(v: &View<'_>) -> usize {
    count_raw(v.ce_orders)
}

/// The entry count in a `ce_orders` region.
pub(crate) fn count_raw(orders: &[u8]) -> usize {
    u16_at(orders, head::COUNT) as usize
}

/// Entry `i` in walk order.
pub fn entry(v: &View<'_>, i: usize) -> Option<CeEntry> {
    if i >= count(v) {
        return None;
    }
    v.ce_entries
        .get(CeEntry::SIZE * i..CeEntry::SIZE * (i + 1))
        .map(entry_from_bytes)
}

/// Every entry in walk order.
pub fn entries<'v>(v: &'v View<'_>) -> impl Iterator<Item = CeEntry> + 'v {
    v.ce_entries
        .as_chunks::<{ CeEntry::SIZE }>()
        .0
        .iter()
        .take(count(v))
        .map(|b| entry_from_bytes(b))
}

/// Whether the entry set changed since `chars` last consumed it.
/// Whether the `CHANGED` flag is set, without clearing it.
pub(crate) fn changed(orders: &[u8]) -> bool {
    u16_at(orders, head::FLAGS) & head::CHANGED != 0
}

pub(crate) fn take_changed(orders: &mut [u8], s: usize) -> bool {
    let f = u16_at(orders, head::FLAGS);
    set_u16(orders, head::FLAGS, f & !(head::CHANGED | head::WIDE));
    if let Some(d) = orders.get_mut(head::DELTA..head::DELTA + s / 4) {
        d.fill(0);
    }
    f & head::CHANGED != 0
}

/// Whether some entry removes abilities or changes control (CR 613.6,
/// 613.1b): what makes a dirty source widen `chars`' walk.
pub(crate) fn special(orders: &[u8]) -> bool {
    u16_at(orders, head::SPECIAL) & 1 != 0
}

/// Whether some entry changes control, or some slot's store controller is
/// still away from its base (CR 613.1b), from a current `ce` (pull first):
/// the one header read that gates the store's follow of layer 2
/// (`gx-core::control::follow`). Written at every build, so a game with no
/// control change reads a clear bit and walks nothing.
pub fn controls(v: &View<'_>) -> bool {
    u16_at(v.ce_orders, head::SPECIAL) & 2 != 0
}

/// Whether the change `chars` has not yet consumed is more than static
/// entries added: `chars` then walks every slot.
pub(crate) fn wide(orders: &[u8]) -> bool {
    u16_at(orders, head::FLAGS) & head::WIDE != 0
}

/// Whether every entry sourced by slot `si` was added since `chars` last
/// consumed (a new object's statics): nothing was walked with them yet.
pub(crate) fn added_src(orders: &[u8], s: usize, si: usize) -> bool {
    orders
        .get(head::DELTA + s / 8 + si / 8)
        .is_some_and(|b| b & (1 << (si % 8)) != 0)
}

/// The slots the entries added since `chars` last consumed may reach (a
/// superset of the objects those entries change), ascending.
pub(crate) fn delta_slots(orders: &[u8], s: usize) -> impl Iterator<Item = usize> + '_ {
    orders
        .get(head::DELTA..head::DELTA + s / 8)
        .unwrap_or(&[])
        .as_chunks::<8>()
        .0
        .iter()
        .enumerate()
        .flat_map(|(k, w)| {
            let mut m = u64::from_le_bytes(*w);
            core::iter::from_fn(move || {
                if m == 0 {
                    return None;
                }
                let b = m.trailing_zeros() as usize;
                m &= m - 1;
                Some(64 * k + b)
            })
        })
}

/// Pulls `ce` current.
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}

// ---------------------------------------------------------------- refresh

/// The zone bit of zone number `z` at `n` seats (02-signature zone byte).
pub fn zone_bit_of(z: u8, n: usize) -> u8 {
    use gx_state::zone;
    let seat_zone = (z as usize) < 3 * n;
    match () {
        _ if seat_zone && z.is_multiple_of(3) => zone_bit::LIBRARY,
        _ if seat_zone && z % 3 == 1 => zone_bit::HAND,
        _ if seat_zone => zone_bit::GRAVEYARD,
        _ if z == zone::battlefield(n) => zone_bit::BATTLEFIELD,
        _ if z == zone::stack(n) => zone_bit::STACK,
        _ if z == zone::exile(n) => zone_bit::EXILE,
        _ if z == zone::command(n) => zone_bit::COMMAND,
        _ => 0,
    }
}

/// The sort key of walk order (613.3, 613.7).
fn key(e: &CeEntry) -> (u8, u8, u32, u16, u8) {
    (
        e.layer,
        (e.flags & flag::CDA == 0) as u8,
        e.ts,
        e.effect,
        e.part,
    )
}

struct Builder<'b> {
    out: &'b mut [u8],
    n: usize,
    /// The [`head::SPECIAL`] bits of the parts pushed: bit 0 makes `chars`
    /// widen its walk from any dirty source (see `chars::seed`).
    special: u16,
}

impl Builder<'_> {
    /// Notes a pushed part's op in the header bits.
    fn mark(&mut self, op: Option<part::Op>) {
        self.special |= match op {
            Some(part::Op::Control) => 3,
            Some(part::Op::RemoveAll) => 1,
            Some(part::Op::Copy) => 4,
            _ => 0,
        };
    }

    fn push(&mut self, e: CeEntry) -> Result<(), DeriveError> {
        let at = CeEntry::SIZE * self.n;
        let dst = self
            .out
            .get_mut(at..at + CeEntry::SIZE)
            .ok_or(DeriveError::Capacity(ID))?;
        dst.copy_from_slice(&entry_to_bytes(&e));
        self.n += 1;
        Ok(())
    }

    /// Insertion sort into walk order; entries are few (S/2 at most).
    fn sort(&mut self) {
        for i in 1..self.n {
            let mut j = i;
            while j > 0 {
                let (lo, hi) = self.out.split_at_mut(CeEntry::SIZE * j);
                let (Some(a), Some(b)) = (
                    lo.get_mut(CeEntry::SIZE * (j - 1)..),
                    hi.get_mut(..CeEntry::SIZE),
                ) else {
                    break;
                };
                if key(&entry_from_bytes(a)) <= key(&entry_from_bytes(b)) {
                    break;
                }
                a.swap_with_slice(b);
                j -= 1;
            }
        }
        for i in 0..self.n {
            let at = CeEntry::SIZE * i;
            if let Some(b) = self.out.get_mut(at..at + CeEntry::SIZE) {
                let mut e = entry_from_bytes(b);
                e.order = i as u16;
                b.copy_from_slice(&entry_to_bytes(&e));
            }
        }
    }
}

/// Layer parts of `rec`: its routine's parts from `rec.part` on, up to the
/// first that is not a layer part (06: `CeRecord` 1 to 1..* `CeEntry`).
fn record_parts(rec: &CeRecord, prog: &dyn Program) -> u8 {
    let mut n = 0;
    while n < RECORD_PARTS && prog.part(rec.routine, rec.part.wrapping_add(n)).is_some() {
        n += 1;
    }
    n
}

fn record_entry(
    k: usize,
    effect: usize,
    rec: &CeRecord,
    i: u8,
    multi: bool,
    prog: &dyn Program,
) -> Option<CeEntry> {
    let part = rec.part.wrapping_add(i);
    let p = prog.part(rec.routine, part)?;
    let mut flags = 0;
    if p.cda {
        flags |= flag::CDA;
    }
    if rec.flags() & ce_flag::LOCKED != 0 {
        flags |= flag::LOCKED;
    }
    if multi {
        flags |= flag::MULTI;
    }
    Some(CeEntry {
        src: rec.src,
        ts: rec.ts,
        scope: rec.scope,
        routine: rec.routine,
        part,
        layer: p.layer,
        record: k as u16,
        filter: 0,
        order: 0,
        value: 0,
        flags,
        zones: zone_bit::ALL,
        text_map: 0,
        cluster: 0,
        effect: effect as u16,
        reserve: 0,
    })
}

/// Pushes every live record's parts; effect ids are dense from 0 (F15).
/// Returns the next free effect id.
fn add_records(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
) -> Result<usize, DeriveError> {
    let mut effect = 0;
    for (k, rec) in f.ce.iter().enumerate() {
        if derive::has(f.ce_free, k) {
            continue;
        }
        let parts = record_parts(rec, prog);
        for i in 0..parts {
            if let Some(e) = record_entry(k, effect, rec, i, parts > 1, prog) {
                b.mark(prog.part(e.routine, e.part).map(|p| p.op));
                b.push(e)?;
            }
        }
        effect += 1;
    }
    Ok(effect)
}

fn add_statics(
    f: &Facts<'_>,
    prog: &dyn Program,
    b: &mut Builder<'_>,
    first: usize,
    effects: usize,
) -> Result<(), DeriveError> {
    let mut effect = first;
    // A phased-out permanent's statics do not function (702.26b), and a
    // face-down one has none of its printed abilities (708.2a).
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    for (si, slot) in f.slots.iter().take(f.slot_high).enumerate() {
        // Cheapest tests first: most slots are free or hold a card with no
        // statics, and the zone bit is only needed for one that has some.
        // A store controller still away from its base (`ctl_base`) keeps
        // the control bit on after the last control effect ends, so the
        // store follows layer 2 back (CR 613.1b): one byte read per slot.
        b.special |= u16::from(slot.ctl_base != 0) << 1;
        if slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 {
            continue;
        }
        let statics = prog.statics(slot.card, slot.face);
        if statics.is_empty() {
            continue;
        }
        let here = zone_bit_of(slot.zone, f.n);
        if here == 0 {
            continue;
        }
        let src = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        };
        for st in statics {
            let zones = if st.zones == 0 {
                zone_bit::BATTLEFIELD
            } else {
                st.zones
            };
            if zones & here == 0 {
                continue;
            }
            if effect >= effects {
                return Err(DeriveError::Capacity(ID));
            }
            for i in 0..st.parts {
                let Some(p) = prog.part(st.routine, i) else {
                    continue;
                };
                let mut flags = if p.cda { flag::CDA } else { 0 };
                if st.parts > 1 {
                    flags |= flag::MULTI;
                }
                b.mark(Some(p.op));
                b.push(CeEntry {
                    src: src.to_u32(),
                    ts: slot.timestamp,
                    scope: ce_scope::NONE,
                    routine: st.routine,
                    part: i,
                    layer: p.layer,
                    record: NO_RECORD,
                    filter: 0,
                    order: 0,
                    value: 0,
                    flags,
                    zones,
                    text_map: 0,
                    cluster: 0,
                    effect: effect as u16,
                    reserve: 0,
                })?;
            }
            effect += 1;
        }
    }
    Ok(())
}

const FNV: u32 = 0x811c_9dc5;

fn checksum(h: u32, b: &[u8]) -> u32 {
    // FNV-1a: only "same or different" matters.
    b.iter()
        .fold(h, |h, &x| (h ^ x as u32).wrapping_mul(0x0100_0193))
}

/// Folds every live record's bytes (regs, controller, flags) and its locked
/// set's words into `h`: everything `chars` reads from a record (F12).
fn record_sum(f: &Facts<'_>, mut h: u32) -> u32 {
    let words = f.locked.len() / ce_scope::SETS as usize;
    for (k, rec) in f.ce.iter().enumerate() {
        if derive::has(f.ce_free, k) {
            continue;
        }
        h = checksum(h, &gx_state::event::emit::record_to_bytes(rec));
        if let Some(set) = ce_scope::set(rec.scope) {
            for w in f.locked.get(set * words..(set + 1) * words).unwrap_or(&[]) {
                h = checksum(h, &w.to_le_bytes());
            }
        }
    }
    h
}

/// The record-write count now ([`derive::CE_RECORDS`]).
fn records(dr: &gx_state::event::DerivedRegions<'_>) -> u32 {
    dr.view_generation(derive::CE_RECORDS)
}

/// Whether a rebuild would write the entries and header `ce` holds (06
/// "Incremental behaviour", quiet refresh): built before; no record or
/// locked set written since (the record-write count equals
/// [`derive::CE_SEEN`]); no static entry's source has a dirty input; no
/// dirty slot holds a functioning face with statics now; and, while a
/// locked set is in use, no slot is dirty at all (a zone move takes the
/// moved slot out of every locked set, CR 400.7, which the header's
/// checksum reads). The dirty bits `ce` reads stay set while it is stale
/// ([`derive::takeable`]), so every slot changed since the build is in the
/// summary.
fn quiet(r: &Refresh<'_, '_, '_>) -> bool {
    let dr = &r.parts.dr;
    if r.full || dr.view_generation(derive::CE_SEEN) != records(dr) {
        return false;
    }
    let mut locked = false;
    for i in 0..count_raw(r.parts.ce_orders) {
        let e = entry_from_bytes(r.parts.ce_entries.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        if e.record == NO_RECORD && dr.dirty_slot(e.src as u16 as usize) & SLOT_INPUTS != 0 {
            return false;
        }
        locked |= ce_scope::set(e.scope).is_some();
    }
    !derive::any_dirty(dr, SLOT_INPUTS, |si| {
        locked || functions(r.facts, r.prog, si)
    })
}

/// Whether slot `si` is the source of a static entry now: a face that is
/// not phased out or face down, with a static that functions in its zone
/// (CR 604.5, 604.6; the same tests as [`add_statics`]).
fn functions(f: &Facts<'_>, prog: &dyn Program, si: usize) -> bool {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    if slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 {
        return false;
    }
    let here = zone_bit_of(slot.zone, f.n);
    here != 0
        && prog.statics(slot.card, slot.face).iter().any(|st| {
            let zones = if st.zones == 0 {
                zone_bit::BATTLEFIELD
            } else {
                st.zones
            };
            zones & here != 0
        })
}

/// Rebuilds the entries from the store and program (06 "`ce` refresh"),
/// or keeps them when [`quiet`]. Returns the entries written.
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    if quiet(r) {
        return Ok(0);
    }
    let seen = records(&r.parts.dr);
    let n = rebuild(r)?;
    derive::set_view_generation(&mut r.parts.dr, derive::CE_SEEN, seen);
    Ok(n)
}

/// Builds the sorted entry list from the store and program into the entry
/// region from entry `at` on; returns its length.
fn build(r: &mut Refresh<'_, '_, '_>, at: usize) -> Result<(usize, u16), DeriveError> {
    let effects = 32 * r.work.started.len();
    let out = r
        .parts
        .ce_entries
        .get_mut(CeEntry::SIZE * at..)
        .unwrap_or(&mut []);
    let mut b = Builder {
        out,
        n: 0,
        special: 0,
    };
    let first = add_records(r.facts, r.prog, &mut b)?;
    add_statics(r.facts, r.prog, &mut b, first, effects)?;
    b.sort();
    Ok((b.n, b.special))
}

/// Rebuilds the entries from the store and program (06 "`ce` refresh"),
/// not when [`quiet`]. Returns the entries written.
///
/// An incremental refresh builds the new list after the old one, compares
/// them ([`diff_entries`]), and moves it down. The header tells `chars` what
/// to do: nothing for the same entries, walk the delta set for added
/// statics, walk every slot otherwise.
fn rebuild(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let old_n = u16_at(r.parts.ce_orders, head::COUNT) as usize;
    let old_sum = u32_at(r.parts.ce_orders, head::SUM);
    let side = !r.full && old_n.saturating_mul(2) <= r.parts.ce_entries.len() / CeEntry::SIZE;
    // The new list beside the old; when it does not fit there, over it.
    let ((n, special), side, spilled) = match side.then(|| build(r, old_n)) {
        Some(Ok(b)) => (b, true, false),
        Some(Err(DeriveError::Capacity(_))) => (build(r, 0)?, false, true),
        None => (build(r, 0)?, false, false),
        Some(Err(e)) => return Err(e),
    };
    let diff = match (side, old_n | n) {
        (false, _) => Diff::Wide,
        (true, 0) => Diff::Same,
        (true, _) => compare(r, old_n, n),
    };
    let ents = &mut *r.parts.ce_entries;
    let used = if side {
        ents.copy_within(CeEntry::SIZE * old_n..CeEntry::SIZE * (old_n + n), 0);
        old_n + n
    } else if r.full || spilled {
        ents.len() / CeEntry::SIZE
    } else {
        old_n.max(n)
    };
    // A full refresh rebuilds from zero: the whole tail is cleared (F13).
    let end = (CeEntry::SIZE * used).min(ents.len());
    if let Some(rest) = ents.get_mut(CeEntry::SIZE * n..end) {
        rest.fill(0);
    }
    let sum = record_sum(r.facts, FNV);
    let o = &mut *r.parts.ce_orders;
    let mut flags = if r.full {
        head::CHANGED | head::WIDE
    } else {
        u16_at(o, head::FLAGS)
    };
    flags |= match diff {
        Diff::Same => 0,
        Diff::Added => head::CHANGED,
        Diff::Wide => head::CHANGED | head::WIDE,
    };
    if sum != old_sum {
        flags |= head::CHANGED | head::WIDE;
    }
    set_u16(o, head::COUNT, n as u16);
    set_u16(o, head::FLAGS, flags);
    set_u16(o, head::SPECIAL, special);
    if let Some(x) = o.get_mut(head::SUM..head::SUM + 4) {
        x.copy_from_slice(&sum.to_le_bytes());
    }
    Ok(n as u32)
}

// ---------------------------------------------------------------- durations

/// A point in the turn where durations end (CR 611.2b, 514.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Point {
    /// The cleanup step: "until end of turn" ends (514.2).
    Cleanup,
    /// Step `code` begins: "until <step>" with that code ends.
    StepBegins(u32),
    /// Seat `seat`'s turn begins: "until your next turn" of that seat ends.
    TurnBegins(u8),
    /// Any check: "for as long as" conditions that no longer hold end.
    Check,
    /// The combat phase ends: "until end of combat" ends (511.3).
    EndOfCombat,
}

/// What [`watch`] found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Watch {
    /// Indices written into `out`.
    pub written: usize,
    /// Records whose duration ends now. When it exceeds `written`, the
    /// caller ends the written ones and calls again for the rest (F11).
    pub total: usize,
}

fn ends_at(f: &Facts<'_>, v: &View<'_>, rec: &CeRecord, at: Point) -> bool {
    let on_bf = |r: u32| {
        f.resolve(r).filter(|&s| {
            f.slots
                .get(s)
                .is_some_and(|x| x.zone == gx_state::zone::battlefield(f.n))
        })
    };
    match (rec.dur_kind, at) {
        (dur::END_OF_TURN, Point::Cleanup) | (dur::END_OF_COMBAT, Point::EndOfCombat) => true,
        (dur::UNTIL_STEP, Point::StepBegins(code)) => rec.until == code,
        (dur::UNTIL_YOUR_NEXT_TURN, Point::TurnBegins(s)) => rec.controller() == s,
        (dur::WHILE_ON_BATTLEFIELD, _) => on_bf(rec.until).is_none(),
        // The controller is layer 2's, from `chars` (D12, 611.2b).
        (dur::WHILE_CONTROLLED, _) => !on_bf(rec.until)
            .and_then(|s| crate::chars::get(v, s))
            .is_some_and(|e| e.controller() == rec.controller()),
        _ => false,
    }
}

/// The duration watch (06 "Durations"; D4 puts the call in `act`'s observe
/// step and in the turn and step frames): writes into `out` the indices of
/// the records whose duration ends at `at`, in record order, and says how
/// many end (F11: never silent when `out` is short). `v` is a current
/// `derived` (pull `chars` first): "for as long as you control" reads the
/// layer-2 controller (D12). The caller emits one `CeEnd` for each, as one
/// event batch. Every duration of CR 611.2 ends here; [`dur::INDEFINITE`]
/// never does.
pub fn watch<G: Source + ?Sized>(g: &G, v: &View<'_>, at: Point, out: &mut [u16]) -> Watch {
    let f = g.facts();
    let mut w = Watch {
        written: 0,
        total: 0,
    };
    for (k, rec) in f.ce.iter().enumerate() {
        if derive::has(f.ce_free, k) || !ends_at(&f, v, rec, at) {
            continue;
        }
        if let Some(o) = out.get_mut(w.total) {
            *o = k as u16;
            w.written += 1;
        }
        w.total += 1;
    }
    w
}

/// Whether any entry needs a layer the walk does not build (1a, 1b, 3,
/// player and rules effects; 613.8 dependencies are not built either).
pub fn needs_unbuilt(v: &View<'_>) -> bool {
    entries(v).any(|e| !layer::built(e.layer))
}
