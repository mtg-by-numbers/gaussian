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

mod build;
mod builtin;
mod cond;
mod delta;
pub(crate) mod head;
pub use builtin::{BUILTIN_CONTROL_ROUTINE, BUILTIN_MOD_PT_ROUTINE, part_of};
pub mod part;
mod quiet;
pub mod stamp;

use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, View, ViewId, Work,
};
use build::Builder;
use delta::{Diff, compare};
use gx_state::event::emit::{ce_flag, ce_scope, dur};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeEntry, CeRecord};
use gx_state::zone::status;
use part::{layer, zone_bit};
pub(crate) use quiet::seat_blessed;
use quiet::{cond_reserve, cond_state, quiet};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::Ce;

/// Store facets `ce` reads per slot (06 "Read-sets and write-sets": `ZONE`,
/// `CE`, and the source's card, controller and stamp), `ATTACH`: attachment
/// changes re-decide `CONTROL_REACHED` while control entries are live
/// (CR 613.1b), `PHASING`: a phased-out source's statics do not function
/// (CR 702.26b), `FACE_DOWN`: a face-down permanent has no printed abilities
/// (CR 708.2a), and `DESIGNATION`: designation-gated statics refresh when
/// designations move (CR 726.5).
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::CE
    | facet::CHARS_BASE
    | facet::CONTROLLER
    | facet::TIMESTAMP
    | facet::ATTACH
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::DESIGNATION;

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

/// Entry `i`'s store record id, read in place (the codec's offset 16):
/// [`NO_RECORD`] for a static ability's entry, else a `CeRecord` index.
pub(crate) fn record_at(entries: &[u8], i: usize) -> u16 {
    u16_at(entries, CeEntry::SIZE * i + 16)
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

fn set_u32(b: &mut [u8], at: usize, v: u32) {
    if let Some(x) = b.get_mut(at..at + 4) {
        x.copy_from_slice(&v.to_le_bytes());
    }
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

/// The [`head::special`] bits of a `ce_orders` region.
pub(crate) fn special(orders: &[u8]) -> u32 {
    u32_at(orders, head::SPECIAL)
}

/// The per-build [`head::dyn_code`] byte of a `ce_orders` region.
pub(crate) fn dyn_codes(orders: &[u8]) -> u8 {
    orders.get(head::DYN_CODES).copied().unwrap_or(0)
}

/// Whether some entry changes control, or some slot's store controller is
/// still away from its base (CR 613.1b), from a current `ce` (pull first):
/// the one header read that gates the store's follow of layer 2
/// (`gx-core::control::follow`). Written at every build, so a game with no
/// control change reads a clear bit and walks nothing.
pub fn controls(v: &View<'_>) -> bool {
    special(v.ce_orders) & head::special::CONTROLS != 0
}

/// Whether any live continuous effect removes all abilities (`head::special::REMOVE_ALL`).
pub fn has_remove_all(v: &View<'_>) -> bool {
    special(v.ce_orders) & head::special::REMOVE_ALL != 0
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

/// The `REACH_SRC` source-slot bitmap as 64-bit little-endian words: bit `si`
/// is set when some live entry has `scope == NONE` and `flags & flag::CDA == 0`
/// with source slot `si`.
#[inline]
pub(crate) fn reach_src_words(orders: &[u8], s: usize) -> &[[u8; 8]] {
    let at = head::reach_src_at(s);
    orders.get(at..at + s / 8).unwrap_or(&[]).as_chunks::<8>().0
}

/// Rewrites `REACH_SRC` in `orders` from the final `n` entries in `ents`.
fn write_reach_src(orders: &mut [u8], ents: &[u8], n: usize, s: usize) {
    let at = head::reach_src_at(s);
    let Some(dst) = orders.get_mut(at..at + s / 8) else {
        return;
    };
    dst.fill(0);
    for i in 0..n {
        let (scope, flags) = scope_flags_at(ents, i);
        if scope == ce_scope::NONE && flags & flag::CDA == 0 {
            let si = src_at(ents, i) as u16 as usize;
            if let Some(b) = dst.get_mut(si / 8) {
                *b |= 1 << (si % 8);
            }
        }
    }
}

/// The slots the entries added or removed since `chars` last consumed may
/// reach (a superset of the objects those entries change), ascending.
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

/// Layer parts of `rec`: its routine's parts from `rec.part` on, up to the
/// first that is not a layer part (06: `CeRecord` 1 to 1..* `CeEntry`).
fn record_parts(rec: &CeRecord, prog: &dyn Program) -> u8 {
    let mut n = 0;
    while n < RECORD_PARTS && part_of(prog, rec.routine, rec.part.wrapping_add(n)).is_some() {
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
    let p = part_of(prog, rec.routine, part)?;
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
    if p.op.is_pt_count() {
        flags |= flag::FULL_WALK;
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
        if rec.dur_kind == dur::UNTIL_YOUR_NEXT_TURN && rec.controller() < 8 {
            b.special |= 1 << (head::special::NEXT_TURN_SHIFT + u32::from(rec.controller()));
        }
        let parts = record_parts(rec, prog);
        for i in 0..parts {
            if let Some(e) = record_entry(k, effect, rec, i, parts > 1, prog) {
                b.mark(part_of(prog, e.routine, e.part).map(|p| p.op), e.layer);
                b.push(e)?;
            }
        }
        effect += 1;
    }
    Ok(effect)
}

#[inline(never)]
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
    let conds = prog.has_static_conds();
    let (monarch, blessing) = cond_state(f, conds);
    b.special |= (u32::from(monarch) * head::special::MONARCH)
        | (u32::from(blessing) << head::special::BLESSING_SHIFT);
    let mut bases = 0u8;
    // A program with no static ability answers no slot's statics: one flag
    // test, not one lookup per slot (`Program::has_statics`).
    let statics_on = prog.has_statics();
    for (si, slot) in f.slots.iter().take(f.slot_high).enumerate() {
        // Cheapest tests first: most slots are free or hold a card with no
        // statics, and the zone bit is only needed for one that has some.
        // A store controller still away from its base (`ctl_base`) keeps
        // the control bit on after the last control effect ends, so the
        // store follows layer 2 back (CR 613.1b): one OR per slot. Only the
        // low nibble is the base; the high one is reserved (D8).
        bases |= slot.ctl_base;
        if !statics_on || slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 {
            continue;
        }
        let face = crate::chars::printed_face(prog, slot.card, slot.face);
        let statics = prog.statics(slot.card, face);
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
        let level = if prog.has_class_levels() {
            gx_state::event::emit::class_level(slot.ctl_base)
        } else {
            0
        };
        let cases = prog.has_cases();
        let solved = cases && gx_state::event::emit::is_solved(slot.ctl_base);
        for (idx, st) in statics.iter().enumerate() {
            if level != 0 && level < prog.static_min_level(slot.card, face, idx as u8) {
                continue;
            }
            if cases && !solved && prog.static_requires_solved(slot.card, face, idx as u8) {
                continue;
            }
            let zones = crate::emblem::static_zones(st.zones, slot, prog, f.n);
            if zones & here == 0 {
                continue;
            }
            let Some(reserve) = (!conds).then_some(0).or_else(|| {
                cond_reserve(
                    f,
                    prog,
                    (si, slot),
                    (face, idx as u8),
                    monarch,
                    &mut b.dyn_codes,
                )
            }) else {
                continue;
            };
            if effect >= effects {
                return Err(DeriveError::Capacity(ID));
            }
            push_static_parts(
                prog,
                b,
                st,
                (src.to_u32(), slot.timestamp, zones),
                (effect as u16, reserve),
            )?;
            effect += 1;
        }
    }
    b.special |= (u32::from(bases & 0xF != 0) * head::special::CONTROLS)
        | (u32::from(b.dyn_codes != 0) * head::special::DYNAMIC);
    Ok(())
}

/// Pushes each layer part of one functioning static ability `st` into `b`.
fn push_static_parts(
    prog: &dyn Program,
    b: &mut Builder<'_>,
    st: &part::Static,
    (src, ts, zones): (u32, u32, u8),
    (effect, reserve): (u16, u16),
) -> Result<(), DeriveError> {
    let walk_full = matches!(
        reserve as u8,
        part::static_cond::CONTROLS_AT_LEAST
            | part::static_cond::CONTROLS_COMMANDER
            | part::static_cond::LIFE_AT_LEAST
            | part::static_cond::LIFE_OVER_START
            | part::static_cond::DURING_YOUR_TURN
    );
    for i in 0..st.parts {
        let Some(p) = part_of(prog, st.routine, i) else {
            continue;
        };
        let mut flags = if p.cda { flag::CDA } else { 0 };
        if st.parts > 1 {
            flags |= flag::MULTI;
        }
        if p.op.is_pt_count() || walk_full {
            flags |= flag::FULL_WALK;
        }
        b.mark(Some(p.op), p.layer);
        b.push(CeEntry {
            src,
            ts,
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
            effect,
            reserve,
        })?;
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
fn build(r: &mut Refresh<'_, '_, '_>, at: usize) -> Result<(usize, u32, u8), DeriveError> {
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
        dyn_codes: 0,
        l4_types: 0,
    };
    let first = add_records(r.facts, r.prog, &mut b)?;
    add_statics(r.facts, r.prog, &mut b, first, effects)?;
    b.sort();
    let mut special = b.special;
    if special & head::special::CONTROL_ENTRY != 0
        && delta::control_reached(r.facts, r.prog, b.out, b.n)
    {
        special |= head::special::CONTROL_REACHED;
    }
    if b.l4_types >= 2 && delta::types_reached(r.prog, b.out, b.n) {
        special |= head::special::TYPES_REACHED;
    }
    if (special & head::special::REMOVE_ALL != 0
        && delta::ability_reached(r.facts, r.prog, b.out, b.n))
        || (b.n >= 2 && r.prog.has_part_filters() && delta::keyword_reached(r.prog, b.out, b.n))
    {
        special |= head::special::ABILITY_REACHED;
    }
    if b.n >= 2 && r.prog.has_part_filters() && delta::pt_reached(r.prog, b.out, b.n) {
        special |= head::special::PT_REACHED;
    }
    if b.n >= 2 && r.prog.has_part_filters() && delta::colour_reached(r.prog, b.out, b.n) {
        special |= head::special::COLOUR_REACHED;
    }
    if r.prog.has_part_filters() && delta::status_scoped(r.prog, b.out, b.n) {
        special |= head::special::STATUS_SCOPE;
    }
    Ok((b.n, special, b.dyn_codes))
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
    let old_blessing = (special(r.parts.ce_orders) >> head::special::BLESSING_SHIFT) as u8;
    let side = !r.full && old_n.saturating_mul(2) <= r.parts.ce_entries.len() / CeEntry::SIZE;
    // The new list beside the old; when it does not fit there, over it.
    let ((n, special, dyn_codes), side, spilled) = match side.then(|| build(r, old_n)) {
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
        Diff::Narrow => head::CHANGED,
        Diff::Wide => head::CHANGED | head::WIDE,
    };
    if sum != old_sum || (special >> head::special::BLESSING_SHIFT) as u8 != old_blessing {
        flags |= head::CHANGED | head::WIDE;
    }
    set_u16(o, head::COUNT, n as u16);
    set_u16(o, head::FLAGS, flags);
    set_u32(o, head::SPECIAL, special);
    set_u32(o, head::DYN_CODES, u32::from(dyn_codes));
    // The fresh mask carries the bit the pull reads with it (gx-state
    // `set_dyn`): set only when the last build saw a live-zone dynamic static.
    r.parts.dr.set_dyn(dyn_codes != 0);
    if let Some(x) = o.get_mut(head::SUM..head::SUM + 4) {
        x.copy_from_slice(&sum.to_le_bytes());
    }
    write_reach_src(o, &*r.parts.ce_entries, n, r.parts.dr.s);
    Ok(n as u32)
}

// ---------------------------------------------------------------- durations

mod durations;
pub use durations::{Point, Watch, next_turn_seats, reads_chars, records_unseen, watch};

/// Whether any entry needs a layer the walk does not build (1b, 3,
/// player effects; 613.8 dependencies are not built either).
pub fn needs_unbuilt(v: &View<'_>) -> bool {
    entries(v).any(|e| !layer::built(e.layer))
}
