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
//! walked), and a checksum of what the entries' record hashes do not cover
//! ([`sum`]; the entries are compared one by one). The `ReadIndex` and member
//! sets are not built. The dependency candidates (613.8a) are five bits of the
//! header's `special` word (`head::special`, set in `delta`): `chars::dep`
//! orders a layer by trial application only when its bit is set.

mod apart;
mod build;
pub(crate) mod builtin;
pub(crate) mod cond;
pub(crate) use cond::{cond_at, link_owner, status_source};
pub use cond::{
    cond_of_itself, cond_touch, designated, designations_given, entry_static, seat_has,
};
mod delta;
pub(crate) use delta::for_granted_parts;
pub use delta::tap_scoped;
pub mod ending;
pub(crate) mod head;
pub use builtin::{
    BUILTIN_CONTROL_ROUTINE, BUILTIN_ENTRY_COPY_ROUTINE, BUILTIN_HONE_ROUTINE,
    BUILTIN_MOD_PT_ROUTINE, BUILTIN_RIOT_HASTE_ROUTINE, SHADOW_KEYWORD_ROUTINES, part_of,
};
pub(crate) use head::{
    set_walked_active, set_walked_left, set_walked_step, walked_active, walked_left, walked_step,
};
mod history;
pub(crate) use history::history_scoped;
mod hone;
pub mod linked;
pub mod part;
mod quiet;
pub mod relocate;
pub mod riot;
pub mod stamp;
pub(crate) mod statics;
pub mod sticker;
mod sum;
mod worn;

use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, View, ViewId, Work,
};
use build::Builder;
pub(crate) use build::key;
use delta::{Diff, compare};
use gx_state::event::emit::{ce_flag, ce_scope, dur, left_out, record_layer};
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeEntry, CeRecord};
use part::{layer, zone_bit};
use quiet::quiet;
pub(crate) use quiet::{any_monarch, seat_blessed, seat_designated, seat_max_speed};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::Ce;

/// Store facets `ce` reads per slot (06 "Read-sets and write-sets": `ZONE`,
/// `CE`, and the source's card, controller and stamp), `INCARNATION`: an entry
/// names its source as an object, and a card put on the bottom of a library at
/// random is a new one with no `ZONE` write (CR 400.7), `ATTACH`: attachment
/// changes re-decide `CONTROL_REACHED` while control entries are live
/// (CR 613.1b), `PHASING`: a phased-out source's statics do not function
/// (CR 702.26b), `FACE_DOWN`: a face-down permanent has no printed abilities
/// (CR 708.2a), `DESIGNATION`: designation-gated statics refresh when
/// designations move (CR 726.5), `STICKERS`: a sticker's effect goes with it ([`sticker`]), and `COUNTERS`: the CR 122.1j hone counter's
/// built-in layer-7c effect ([`hone`]) is carried by a counter.
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CE
    | facet::CHARS_BASE
    | facet::CONTROLLER
    | facet::TIMESTAMP
    | facet::ATTACH
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::DESIGNATION
    | facet::STICKERS
    | facet::COUNTERS;

/// Layer parts one `CeRecord` expands to at most (06 "Data": one record, one
/// or more entries).
pub const RECORD_PARTS: u8 = 8;

/// `CeEntry.record` of a static's entry: no store record.
pub const NO_RECORD: u16 = 0xFFFF;

/// The program filter entry `e` tests beside the five tests of its part: a
/// static's (CR 611.3a), or a resolved effect's that only changes the rules, so
/// that its set is not fixed as it begins (CR 611.2c). An effect that changes
/// characteristics or control has a fixed set and answers `None`. Ask
/// [`Program::has_part_filters`](part::Program::has_part_filters) first.
#[inline]
pub fn scope_filter<'p>(
    prog: &'p dyn part::Program,
    e: &CeEntry,
) -> Option<&'p gx_prog::filter::Filter> {
    if e.record != NO_RECORD && (e.layer != layer::RULES || e.scope != ce_scope::NONE) {
        return None;
    }
    // Engine point (CR 611.2c): wrong, a live effect reaches whatever passes the five tests.
    if e.record != NO_RECORD && gx_state::mutant::on("live-effect-filter-unread") {
        return None;
    }
    prog.part_filter(e.routine, e.part)
}

/// `CeEntry.flags` bits (06-ce-entry.toml: cda, locked, granted, full walk,
/// dormant, walk-made), plus `MULTI` in the spare bit.
pub mod flag {
    /// A characteristic-defining ability (613.3).
    pub const CDA: u8 = 1;
    /// Its scope was fixed at resolution (611.2c).
    pub const LOCKED: u8 = 2;
    /// A granted static ability's walk-made entry (CR 113.10, 613.1f).
    pub const GRANTED: u8 = 4;
    /// Needs every object in its scope walked (06 "full_walk").
    pub const FULL_WALK: u8 = 8;
    /// Its ability was absent before its first layer. Set by the walk only.
    pub const DORMANT: u8 = 16;
    /// A static made during the walk in `Scratch.walk_made` (06 "Statics made mid-walk").
    pub const WALK_MADE: u8 = 32;
    /// One part of an effect with several parts (613.6 fixed members).
    pub const MULTI: u8 = 64;
    /// Its locked set holds an object off the battlefield (611.2c).
    pub const OFF_FIELD: u8 = 128;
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

/// The entry from its 32 spec bytes; bytes past the end of `b` read as zero.
/// Out of line: inlined, it costs the refreshes that decode nothing a spill.
#[inline(never)]
pub fn entry_from_bytes(b: &[u8]) -> CeEntry {
    match b.first_chunk::<{ CeEntry::SIZE }>() {
        Some(x) => decode(x),
        None => decode_short(b),
    }
}

/// The entry at the codec's offsets. The length is in the type, so each field
/// is one load, with no bound to test.
#[inline]
fn decode(x: &[u8; CeEntry::SIZE]) -> CeEntry {
    let byte = |i: usize| x.get(i).copied().unwrap_or(0);
    CeEntry {
        src: u32_at(x, 0),
        ts: u32_at(x, 4),
        scope: u32_at(x, 8),
        routine: u16_at(x, 12),
        part: byte(14),
        layer: byte(15),
        record: u16_at(x, 16),
        filter: u16_at(x, 18),
        order: u16_at(x, 20),
        // Fits: the i16 the encoder wrote in two bytes, read back bit for bit.
        value: u16_at(x, 22) as i16,
        flags: byte(24),
        zones: byte(25),
        text_map: byte(26),
        cluster: byte(27),
        effect: u16_at(x, 28),
        reserve: u16_at(x, 30),
    }
}

/// [`entry_from_bytes`] of fewer than 32 bytes: the missing ones are zero.
#[cold]
#[inline(never)]
fn decode_short(b: &[u8]) -> CeEntry {
    let mut x = [0u8; CeEntry::SIZE];
    for (d, &s) in x.iter_mut().zip(b) {
        *d = s;
    }
    decode(&x)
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

/// Entry `i`'s effect id, read in place (the codec's offset 28).
pub(crate) fn effect_at(entries: &[u8], i: usize) -> u16 {
    u16_at(entries, CeEntry::SIZE * i + 28)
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

#[inline]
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

/// The entries whose source is `o`: the object there is now, not another that its slot held before (CR 400.7).
pub fn of_source<'v>(v: &'v View<'_>, o: ObjRef) -> impl Iterator<Item = CeEntry> + 'v {
    entries(v).filter(move |e| e.src == o.to_u32())
}

/// Whether the entry set changed since `chars` last consumed it.
/// Whether the `CHANGED` flag is set, without clearing it.
pub(crate) fn changed(orders: &[u8]) -> bool {
    u16_at(orders, head::FLAGS) & head::CHANGED != 0
}

pub(crate) fn take_changed(orders: &mut [u8], s: usize) -> bool {
    let f = u16_at(orders, head::FLAGS) & !head::ALL_FLAGS;
    set_u16(orders, head::FLAGS, f);
    if let Some(d) = orders.get_mut(head::DELTA..head::DELTA + s / 4) {
        d.fill(0);
    }
    f & head::CHANGED != 0
}

/// The [`head::special`] bits of a `ce_orders` region.
#[inline]
pub(crate) fn special(orders: &[u8]) -> u32 {
    u32_at(orders, head::SPECIAL)
}

/// Whether, as of the last `ce` build, some effect gives an object an ability (CR 113.10, 613.1f).
#[inline]
pub fn grants(v: &View<'_>) -> bool {
    special(v.ce_orders) & head::special::GRANTS_TRIGGER != 0
}

/// Whether, as of the last `ce` build, a static's filter or a counted part
/// reads a status-only facet ([`head::special::STATUS_SCOPE`]): `chars` then
/// walks a slot whose status alone moved instead of patching its status.
pub fn status_scoped(v: &View<'_>) -> bool {
    special(v.ce_orders) & head::special::STATUS_SCOPE != 0
}

/// The per-build [`head::dyn_code`] mask of a `ce_orders` region.
pub(crate) fn dyn_codes(orders: &[u8]) -> u16 {
    u16_at(orders, head::DYN_CODES)
}

/// The seats that held the monarch designation at the last build that
/// recorded [`head::dyn_code::HOST_MONARCH`] ([`head::MONARCH_SEATS_SHIFT`]).
fn monarch_seats(orders: &[u8]) -> u8 {
    (u32_at(orders, head::DYN_CODES) >> head::MONARCH_SEATS_SHIFT) as u8
}

/// The seats of the game holding the monarch designation now (CR 726.1): one at most.
pub(crate) fn crowned_seats(f: &Facts<'_>) -> u8 {
    quiet::monarch_seats(f)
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

/// Whether the change `chars` has not yet consumed is one it cannot tell apart
/// entry by entry: `chars` then walks every slot an entry can reach.
pub(crate) fn wide(orders: &[u8]) -> bool {
    u16_at(orders, head::FLAGS) & head::WIDE != 0
}

/// Whether nothing says what the last walked entries reached: every slot then.
pub(crate) fn unknown(orders: &[u8]) -> bool {
    u16_at(orders, head::FLAGS) & head::UNKNOWN != 0
}

/// The `head::FLAGS` word written by `ce` (`CHANGED`, `WIDE`, `UNKNOWN`,
/// `GRANTS_STATIC`, `KEYWORD_SCOPE`, and the departed-seats byte).
#[inline]
pub(crate) fn flags(orders: &[u8]) -> u16 {
    u16_at(orders, head::FLAGS)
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
    // CR 613.10: an effect on a player reaches no object; its readers read the record.
    if record_layer(rec) == layer::PLAYER {
        return 0;
    }
    let mut n = 0;
    while n < RECORD_PARTS && part_of(prog, rec.routine, rec.part.wrapping_add(n)).is_some() {
        n += 1;
    }
    n
}

fn record_entry(
    (k, hash, off): (usize, u32, u8),
    effect: usize,
    rec: &CeRecord,
    i: u8,
    multi: bool,
    prog: &dyn Program,
) -> Option<CeEntry> {
    let part = rec.part.wrapping_add(i);
    let p = part_of(prog, rec.routine, part)?;
    let mut flags = off;
    if p.cda {
        flags |= flag::CDA;
    }
    if rec.flags() & ce_flag::LOCKED != 0 {
        flags |= flag::LOCKED;
    }
    if multi {
        flags |= flag::MULTI;
    }
    if p.op.is_anew() {
        flags |= flag::FULL_WALK;
    }
    // Two bytes each of the record's hash, or the keywords it found: no walk reads more of it.
    let hash = if finds(&p) {
        gx_prog::keyword_set::word([rec.regs[0], rec.regs[1]])
    } else {
        hash
    };
    Some(CeEntry {
        src: rec.src,
        ts: rec.ts,
        scope: rec.scope,
        routine: rec.routine,
        part,
        layer: p.layer,
        record: k as u16,
        // The record's hash ([`sum`]): bytes the entry comparison reads.
        filter: hash as u16,
        order: 0,
        // Fits: `as u16` keeps 16 bits of the hash, reinterpreted as an opaque i16 key.
        value: (hash >> 16) as u16 as i16,
        flags,
        zones: zone_bit::ALL,
        text_map: 0,
        cluster: left_out(rec),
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
    for (w, &free) in f.ce_free.iter().enumerate() {
        let mut live = !free;
        while live != 0 {
            let k = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            let Some(rec) = f.ce.get(k) else {
                break;
            };
            let of = |s: u8| 1u8.checked_shl(s.into()).unwrap_or(0);
            let turns_of = match rec.dur_kind {
                dur::UNTIL_YOUR_NEXT_TURN | dur::END_OF_YOUR_NEXT_TURN => of(rec.controller()),
                // Anyone may control the object by then.
                dur::END_OF_COMBAT_OF => u8::MAX,
                dur::DURING_NEXT_TURN_OF if rec.until == dur::OF_ITS_CONTROLLER => u8::MAX,
                dur::DURING_NEXT_TURN_OF => of(rec.until as u8),
                _ => 0,
            };
            b.special |= u32::from(turns_of) << head::special::NEXT_TURN_SHIFT;
            // CR 611.2a: an effect of a turn to come applies to nothing now.
            if dur::asleep(rec.dur_kind) {
                continue;
            }
            let parts = record_parts(rec, prog);
            // CR 613.6: each part of the effect applies in its own layer. Engine
            // point: the effect applies its first part alone.
            let parts = if gx_state::mutant::on("first-part-only") {
                parts.min(1)
            } else {
                parts
            };
            let at = (k, sum::record_hash(rec), sum::off_field(f, rec));
            for i in 0..parts {
                if let Some(e) = record_entry(at, effect, rec, i, parts > 1, prog) {
                    let p = part_of(prog, e.routine, e.part);
                    b.mark(prog, p.as_ref(), e.layer);
                    b.push(e)?;
                }
            }
            effect += 1;
        }
    }
    Ok(effect)
}

/// Whether part `p` says that its objects can't have or gain its keywords (CR 113.11).
pub fn bars(p: &part::Part) -> bool {
    p.op == part::Op::RemoveKeywords && p.arg & gx_prog::cant_have::CANT_HAVE != 0
}

/// Whether the record of the keyword part `p` keeps which of its keywords it gives, found as the effect
/// was made (CR 611.2c; [`gx_prog::keyword_set`]).
#[inline]
pub const fn finds(p: &part::Part) -> bool {
    p.from_regs && matches!(p.op, part::Op::AddKeywords)
}

/// Added to the timestamp of a part that gives what the permanents of a set have.
const AFTER_WHAT_IS_GIVEN: u32 = 1 << 31;

/// The timestamp the entry of a static's part `p` sorts by, `ts` being the static's: no effect,
/// newer or not, gives a keyword past one that says its objects can't have it, so that one comes
/// last in its layer (CR 113.11). One that gives the abilities of the permanents of a set depends on
/// every effect that gives or takes theirs (CR 613.8a), so it comes behind them; two of them keep
/// their order (613.8b).
pub(crate) fn static_ts(p: &part::Part, ts: u32) -> u32 {
    // Engine point (CR 113.11, wrong): a keyword given later is there.
    if bars(p) && !gx_state::mutant::on("barred-keyword-given-later") {
        u32::MAX
    } else if p.op == part::Op::GrantActivatedOf
        && p.arg & gx_prog::count::SET_BATTLEFIELD != 0
        // Engine point (CR 613.8a, wrong): what a member is given later is not there to give.
        && !gx_state::mutant::on("set-read-before-what-its-members-are-given")
    {
        ts | AFTER_WHAT_IS_GIVEN
    } else {
        ts
    }
}

/// The part entry `e` applies: its routine's, with the keywords its record found (CR 611.2c), less those
/// it leaves out (CR 113.11).
#[inline]
pub fn entry_part(prog: &dyn Program, e: &CeEntry) -> Option<part::Part> {
    let mut p = part_of(prog, e.routine, e.part)?;
    if p.op != part::Op::AddKeywords {
        return Some(p);
    }
    if finds(&p) {
        let word = gx_prog::keyword_set::word([e.filter as i16, e.value]);
        p.arg = gx_prog::keyword_set::given(p.arg, p.ext, word);
    }
    if e.cluster != 0 {
        p.arg &= !gx_prog::cant_have::bits(e.cluster);
    }
    Some(p)
}

/// Pushes each layer part of one functioning static ability `st` into `b`, or of the sticker of row
/// `text_map - 1` where that is not 0 ([`sticker`]).
fn push_static_parts(
    prog: &dyn Program,
    b: &mut Builder<'_>,
    st: &part::Static,
    (src, ts, zones): (u32, u32, u8),
    (effect, reserve, text_map): (u16, u16, u8),
    kept_walk: bool,
) -> Result<(), DeriveError> {
    let walk_full = cond::walks_full(reserve as u8, kept_walk);
    for i in 0..st.parts {
        let Some(p) = part_of(prog, st.routine, i) else {
            continue;
        };
        let mut flags = if p.cda { flag::CDA } else { 0 };
        if st.parts > 1 {
            flags |= flag::MULTI;
        }
        if p.op.is_anew() || walk_full {
            flags |= flag::FULL_WALK;
            // CR 607.2a: a row that links a card to the source may be written after the card moved.
            if p.op.reads_linked(p.arg) {
                b.dyn_codes |= head::dyn_code::LINKED_CREATURE_CARD;
            }
        }
        b.mark(prog, Some(&p), p.layer);
        if p.layer == layer::L6 && (p.filter.attached || (!p.filter.self_only && !p.cda)) {
            b.has_l6_scope = true;
        }
        b.push(CeEntry {
            src,
            ts: static_ts(&p, ts),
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
            text_map,
            cluster: 0,
            effect,
            reserve,
        })?;
    }
    Ok(())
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

/// `head::FLAGS` bits written by every `ce` build and preserved by `take_changed`.
const BUILD_FLAGS: u16 = head::GRANTS_STATIC | head::KEYWORD_SCOPE;

/// Builds the sorted entry list from the store and program into the entry
/// region from entry `at` on; returns its length, `SPECIAL`, `DYN_CODES` and
/// [`BUILD_FLAGS`].
fn build(r: &mut Refresh<'_, '_, '_>, at: usize) -> Result<(usize, u32, u16, u16), DeriveError> {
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
        grants_static: false,
        has_l6_scope: false,
        has_l6_kw_of: false,
        sets_given: 0,
    };
    let first = add_records(r.facts, r.prog, &mut b)?;
    statics::add(r.facts, r.prog, &mut b, first, effects)?;
    b.sort();
    let mut special = b.special;
    if special & head::special::CONTROL_ENTRY != 0
        && delta::control_reached(r.facts, r.prog, b.out, b.n)
    {
        special |= head::special::CONTROL_REACHED;
    }
    if b.l4_types >= 2 && apart::types_reached(r.facts, r.prog, (b.out, b.n), special) {
        special |= head::special::TYPES_REACHED;
    }
    let (kw_reached, kw_scope) =
        if b.has_l6_kw_of || ((b.has_l6_scope || b.grants_static) && r.prog.has_part_filters()) {
            delta::keyword_reached(r.prog, b.out, b.n, b.grants_static)
        } else {
            (false, false)
        };
    if (special & head::special::REMOVE_ALL != 0
        && (b.grants_static || delta::ability_reached(r.facts, r.prog, b.out, b.n)))
        || kw_reached
        || b.sets_given > 1
    {
        special |= head::special::ABILITY_REACHED;
    }
    if (b.n >= 2 || b.grants_static)
        && r.prog.has_part_filters()
        && delta::pt_reached(r.prog, b.out, b.n, b.grants_static)
    {
        special |= head::special::PT_REACHED;
    }
    if b.n >= 2 && r.prog.has_part_filters() && delta::colour_reached(r.prog, b.out, b.n) {
        special |= head::special::COLOUR_REACHED;
    }
    let (status, history) = delta::status_scoped(r.prog, b.out, b.n);
    if status {
        special |= head::special::STATUS_SCOPE;
    }
    // CR 700.9, 611.3a: a scope that reads attachment state is re-walked with
    // its attachments, so the walk widens to the battlefield.
    if worn::worn_scoped(r.prog, b.out, b.n) {
        special |= head::special::WORN_SCOPE | head::special::FULL_WALK_ANY;
    }
    // CR 611.3a: a scope that reads the this-turn history flags (written with the
    // seat's this-turn facts, `TALLY` and `HISTORY`) is re-walked as a turn-history condition is.
    let codes = b.dyn_codes
        | if history {
            head::dyn_code::TURN_HISTORY
        } else {
            0
        };
    if history {
        special |= head::special::DYNAMIC | head::special::FULL_WALK_ANY;
    }
    let build_flags = (u16::from(b.grants_static) * head::GRANTS_STATIC)
        | (u16::from(kw_scope) * head::KEYWORD_SCOPE);
    Ok((b.n, special, codes, build_flags))
}

/// Rebuilds the entries from the store and program (06 "`ce` refresh"),
/// not when [`quiet`]. Returns the entries written.
///
/// An incremental refresh builds the new list after the old one, compares
/// them ([`diff_entries`]), and moves it down. The header tells `chars` what
/// to do: nothing for the same entries, walk the delta set for entries that
/// came or went narrowly (statics, and records outside [`sum::RISKY`]
/// states), walk every slot otherwise.
fn rebuild(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let old_n = u16_at(r.parts.ce_orders, head::COUNT) as usize;
    let old_flags = u16_at(r.parts.ce_orders, head::FLAGS);
    let old_sum = u32_at(r.parts.ce_orders, head::SUM);
    let old_special = special(r.parts.ce_orders);
    let old_blessing = (old_special >> head::special::BLESSING_SHIFT) as u8;
    let old_word = u32_at(r.parts.ce_orders, head::DYN_CODES);
    let old_crown = old_word >> head::MONARCH_SEATS_SHIFT;
    let side = !r.full && old_n.saturating_mul(2) <= r.parts.ce_entries.len() / CeEntry::SIZE;
    // The new list beside the old; when it does not fit there, over it.
    let ((n, special, dyn_codes, ce_head_flags), side, spilled) =
        match side.then(|| build(r, old_n)) {
            Some(Ok(b)) => (b, true, false),
            Some(Err(DeriveError::Capacity(_))) => (build(r, 0)?, false, true),
            None => (build(r, 0)?, false, false),
            Some(Err(e)) => return Err(e),
        };
    let diff = match (side, old_n | n) {
        (false, _) => Diff::Lost,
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
    let sum = sum::record_sum(r.facts, r.prog, special & sum::RISKY != 0);
    let o = &mut *r.parts.ce_orders;
    let mut flags = (if side { u16_at(o, head::FLAGS) } else { 0 }) & !BUILD_FLAGS | ce_head_flags;
    // The departed seats are kept only beside what `chars` records them for (CR 800.4a).
    if special & crate::derive::dynamic::TAKING == 0 {
        flags &= (1 << head::LEFT_SHIFT) - 1;
    }
    flags |= match diff {
        Diff::Same => 0,
        Diff::Narrow => head::CHANGED,
        Diff::Wide => head::CHANGED | head::WIDE,
        Diff::Lost => head::CHANGED | head::WIDE | head::UNKNOWN,
    };
    if sum != old_sum || (special >> head::special::BLESSING_SHIFT) as u8 != old_blessing {
        flags |= head::CHANGED | head::WIDE;
    }
    // The seats a host-monarch condition read, for the quiet test (CR 726.2).
    let seats = if dyn_codes & head::dyn_code::HOST_MONARCH != 0 {
        quiet::monarch_seats(r.facts)
    } else {
        0
    };
    // The walk reads the crown (CR 726.2, 611.3a), which `chars`' stamp does
    // not: the same entries, another crown, so `chars` walks again.
    if u32::from(seats) != old_crown & 0xff {
        flags |= head::CHANGED | head::WIDE;
    }
    // The active player `chars` last walked with stays while a condition reads it.
    let walked = if dyn_codes & (head::dyn_code::DURING_YOUR_TURN | head::dyn_code::DURING_STEP)
        != 0
        && !r.full
    {
        old_word & (0xff << head::ACTIVE_SHIFT)
    } else {
        0
    };
    set_u16(o, head::COUNT, n as u16);
    set_u16(o, head::FLAGS, flags);
    set_u32(o, head::SPECIAL, special);
    set_u32(
        o,
        head::DYN_CODES,
        u32::from(dyn_codes) | (u32::from(seats) << head::MONARCH_SEATS_SHIFT) | walked,
    );
    finish_orders(
        r,
        (n, flags, sum, dyn_codes),
        (diff, old_flags, old_sum, old_special, old_word),
    );
    Ok(n as u32)
}

/// Writes the `ce_orders` tail (read hints, `DYN` bit, checksum, `REACH_SRC`)
/// and bumps `CE_OUT` when `ce`'s output differs from the previous build.
#[inline]
fn finish_orders(
    r: &mut Refresh<'_, '_, '_>,
    (n, flags, sum, dyn_codes): (usize, u16, u32, u16),
    (diff, old_flags, old_sum, old_special, old_word): (Diff, u16, u32, u32, u32),
) {
    let o = &mut *r.parts.ce_orders;
    crate::chars::seed::record_reads(r.facts, r.prog, o, &*r.parts.ce_entries);
    // The fresh mask carries the bit the pull reads with it (gx-state
    // `set_dyn`): set only when the last build saw a live-zone dynamic static.
    r.parts.dr.set_dyn(dyn_codes != 0);
    if let Some(x) = o.get_mut(head::SUM..head::SUM + 4) {
        x.copy_from_slice(&sum.to_le_bytes());
    }
    write_reach_src(o, &*r.parts.ce_entries, n, r.parts.dr.s);
    let output_changed = r.full
        || !matches!(diff, Diff::Same)
        || sum != old_sum
        || u32_at(o, head::SPECIAL) != old_special
        || (u32_at(o, head::DYN_CODES) & 0x00FF_FFFF) != (old_word & 0x00FF_FFFF)
        || (flags & BUILD_FLAGS) != (old_flags & BUILD_FLAGS);
    if output_changed {
        derive::bump_ce_out(&mut r.parts.dr);
    }
}

// ---------------------------------------------------------------- durations

mod durations;
pub use durations::{
    Point, Watch, combat_settled, has_extra_turn_tag, is_that_combat, lapse_reads, never_ends,
    next_turn_seats, reads_chars, records_unseen, until_step, wakes, wakes_in_combat,
    wakes_in_extra_turn, wakes_on_any_extra, watch,
};

/// Whether any entry needs a layer the walk does not build (1b,
/// player effects).
pub fn needs_unbuilt(v: &View<'_>) -> bool {
    entries(v).any(|e| !layer::built(e.layer))
}
