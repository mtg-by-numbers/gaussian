//! `gx-view::repl_index`: kind-mask buckets for replacement effects.
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) ("Data",
//! "Incremental behaviour"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The view lives in `derived` (D1) as fixed parts (07 "Data"): E entries of
//! 16 bytes (`ReplEntry`, generated from `07-repl-entry.toml`), an E-bit
//! `live` set, one E-bit set per bucket id (03 "Bucket keys",
//! `gx_state::event::bucket`), the u128 kind mask (D24), the u16 zone-move
//! class mask, the per-seat can't-lose mask byte (bit `k`: seat `k` cannot
//! lose the game right now, CR 104.3a), `by_object` per slot and `next` per
//! entry. E is S/4.
//!
//! Sources: every slot whose definition carries replacement entries (a
//! visible battlefield card, or a commander outside the command zone, which
//! carries the 903.9b rules entry), and every used shield row of the store
//! (CR 615.7). A body shield row (`shield_flag::BODY`) takes its definition
//! from the program by its creating routine (`Program::repl_routine`, D-M1S-3).
//! A source's abilities are read through [`defs`]: a reserved
//! stub card id's from [`stub`], a hand-built table of definitions keyed by
//! the ids from [`stub::FIRST`] up, and any other card's from the program
//! ([`crate::ce::part::Program::repl_defs`], read only when the program
//! serves any), so a real card lists its own entries and a program with no
//! such card lists none. Only the `chars` layer-6 flag (abilities lost) and
//! the slot's zone, phasing, face-down status and face are read besides.
//!
//! A refresh is quiet (nothing written) when no shield row moved and no slot
//! the dirty summary or the owed set names is, or was, a source. Otherwise it
//! rebuilds in one of three forms (`build.rs`): full (a view never built, a
//! rebuild owed, or the game's commander test changed) zeroes the region and
//! visits every slot and shield row; the shields form, when only shield rows
//! moved, keeps the slot entries and writes the shield tail again; the slots
//! form updates the kept source-slot set for the dirty and owed slots only
//! and writes the entries again from its set bits. All three write the same
//! bytes. Presence depends only on a source's zone, abilities and
//! phasing (CR 614.4): a phased-out permanent is treated as though it does
//! not exist (CR 702.26b) and a face-down one has no abilities (CR 708.2a),
//! so neither is indexed; a used-up shield (remaining 0) is not either.
//! Filters and qualifier rows run at probe time (gx-core `replace`). An
//! index with no room left is [`DeriveError::Capacity`] (07 "Failure modes").

use crate::derive::{self, Buffer, DeriveError, Program, Pull, Source, ViewId, Work};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{EventKind, bucket};
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone::ZoneClass;

mod build;
pub(crate) use build::{OWED, refresh};
pub use build::{body_resolves, body_source, body_text, may_hear, shield_prevents};
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use build::{form_counts, reset_form_counts};

mod bits;
mod cant;
mod codec;
use codec::{entry_bytes, entry_from, put_u16, u16_at};
pub mod chance;
pub mod commander;
mod counters;
mod defs;
pub mod everywhere;
pub mod given;
pub mod junkyard;
pub mod permanent;
pub mod rebound;
mod same;
pub mod skip_step;
pub mod unearth;
pub mod yard_grant;
pub use bits::{count, first, from_bytes, has, insert, is_empty, remove, to_bytes};
pub use commander::{COMMANDER_ZQ, commander_def, commander_here};
pub use commander::{commander_draw_def, commander_drawable};
pub use counters::defs_of as counter_defs;
pub use counters::{finality_def, shield_damage_def, shield_destroy_def};
pub use defs::{active_defs, defs};
pub use gx_prog::repl::{class, drawn, filter, flags, less, program, reflex, routine};
pub use unearth::{unearth_def, unearth_here};

/// The qualifier row of a replacement of getting energy (`gx_prog::repl::qual::ENERGY`).
pub mod energy {
    pub use gx_prog::repl::qual::ENERGY as QUAL;
}

/// Packing of a counter-placement replacement's routine argument (`gx_prog::repl::put_counters`).
pub mod put_counters {
    pub use gx_prog::repl::put_counters::*;
    pub use gx_prog::repl::qual::PUT_COUNTERS as QUAL;
}

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::ReplIndex;

/// Slot facets an entry's presence reads (07 "Read-sets and write-sets").
/// `FACE_DOWN` stands in for the abilities `chars` will supply (CR 708.2a).
/// `DESIGNATION` carries the commander marker the 903.9b entries read and the
/// unearth fact of the facts word the 702.84a entries read, `LINK` is kept
/// for the spec's read-set row (07), and `CONTROLLER` is the
/// source controller the can't-lose mask reads (CR 104.3a, 108.4).
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::DESIGNATION
    | facet::LINK
    | facet::CONTROLLER
    | facet::COUNTERS;

/// Seat-side inputs: the shield table and the effect set (stamp only).
pub const SEAT_INPUTS: FacetSet = facet::SHIELDS | facet::CE;

/// The most entries a `repl_index` holds: E = S/4 at the eight-seat layout
/// (320 at S = 1,280, ledger v2; 01 "Byte ledger").
pub const MAX_E: usize = gx_state::store::n8::S / 4;

/// Bytes of an E-bit set at [`MAX_E`] (a frame's set field is at most this).
pub const SET_BYTES: usize = MAX_E / 8;

/// An E-bit set, E at most [`MAX_E`].
pub type Bits = [u64; MAX_E.div_ceil(64)];

/// The empty set.
pub const EMPTY: Bits = [0; MAX_E.div_ceil(64)];

/// Qualifier rows (07 "Algorithms": `qual_test`): an entry's `qualifier`
/// byte is 0 for "any" or `k` for row `k - 1`, a cause mask and from-zone
/// and to-zone masks (one bit per [`ZoneKind`]), or a kind's own row
/// ([`COMBAT`], [`WON`]).
pub mod qual {
    pub use gx_prog::repl::qual::*;
    use gx_state::event::emit::leave_cause;
    use gx_state::zone::{Cause, ZoneKind};

    /// One qualifier row.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Row {
        /// One bit per `ZoneMove` cause (u8, at most 32).
        pub causes: u32,
        /// One bit per from-zone kind.
        pub from: u32,
        /// One bit per to-zone kind.
        pub to: u32,
    }

    /// Every cause or zone kind.
    pub const ALL: u32 = u32::MAX;

    const CREATE: u32 = 1 << Cause::Create as u32;
    /// Each row's causes; every row takes any from-zone and to-zone. A
    /// kind's own row ([`COMBAT`], [`WON`]) has none: the probe reads the
    /// event's flag or its winner mask instead.
    const CAUSES: [u32; 4] = [
        1 << Cause::Destroy as u32,
        CREATE,
        ALL & !CREATE,
        1 << leave_cause::LOSE as u32,
    ];

    /// Row `q`, or `None` for [`ANY`] and an id with no row (a kind's own
    /// row, [`COMBAT`] or [`WON`], is no cause row: the probe reads the
    /// event).
    pub fn row(q: u8) -> Option<Row> {
        let causes = match q {
            DISCARDED => 1 << Cause::Discard as u32,
            RESOLVED => 1 << Cause::Resolve as u32,
            MILLED => 1 << Cause::Mill as u32,
            SACRIFICED => 1 << Cause::Sacrifice as u32,
            EXILED => 1 << Cause::Exile as u32,
            _ => *CAUSES.get(usize::from(q.checked_sub(1)?))?,
        };
        let (from, to) = (ALL, ALL);
        Some(Row { causes, from, to })
    }

    fn bit(v: u8) -> u32 {
        1u32.checked_shl(u32::from(v)).unwrap_or(0)
    }

    /// Whether an event with `cause` from `from` to `to` passes qualifier `q`.
    /// An id with no row passes nothing.
    pub fn test(q: u8, cause: u8, from: ZoneKind, to: ZoneKind) -> bool {
        if q == ANY {
            return true;
        }
        row(q).is_some_and(|r| {
            r.causes & bit(cause) != 0 && r.from & bit(from as u8) != 0 && r.to & bit(to as u8) != 0
        })
    }
}

/// One replacement definition of a card: an entry without its source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReplDef {
    /// The event kind it replaces (its bucket key's kind, 03).
    pub kind: EventKind,
    /// For `ZoneMove`: the zone-move classes it can hit, one bit per
    /// [`ZoneClass`] (07 "Data": "would die" is `Die`).
    pub zq: u16,
    /// Its [`qual`] row id, 0 = any.
    pub qualifier: u8,
    /// Its [`class`].
    pub class: u8,
    /// Its [`flags`].
    pub flags: u8,
    /// Its [`routine`].
    pub routine: u16,
    /// Its affected [`filter`].
    pub affected: u16,
    /// Its source [`filter`].
    pub source: u16,
}

pub mod stub;

/// "None" in `by_object`, `next` and a shield link.
pub const NIL: u16 = 0xFFFF;

/// Byte offsets of the parts in a `repl_index` region of E entries at S slots
/// (07 "Data"; `gx_state::store::index_bytes` counts the same parts).
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// Entries E.
    pub e: usize,
    /// Slots S.
    pub s: usize,
}

impl Layout {
    /// The layout of a region of `len` bytes at `s` slots, if it is one.
    pub const fn of(len: usize, s: usize) -> Option<Self> {
        let e = s / 4;
        if len == gx_state::store::repl_index_bytes(e, s) && e <= MAX_E && e.is_multiple_of(8) {
            Some(Self { e, s })
        } else {
            None
        }
    }
    const fn set_bytes(&self) -> usize {
        self.e / 8
    }
    const fn live(&self) -> usize {
        ReplEntry::SIZE * self.e
    }
    const fn bucket(&self, b: usize) -> usize {
        self.live() + self.set_bytes() * (1 + b)
    }
    const fn kinds(&self) -> usize {
        self.bucket(bucket::MAX)
    }
    const fn zq(&self) -> usize {
        self.kinds() + 16
    }
    /// The per-seat can't-lose mask byte, after the u16 `zq` (CR 104.3a).
    const fn cant_lose(&self) -> usize {
        self.zq() + 2
    }
    const fn by_object(&self) -> usize {
        self.cant_lose() + 1
    }
    const fn next(&self) -> usize {
        self.by_object() + 2 * self.s
    }
}

/// A read view of a current `repl_index`.
pub struct ReplIndex<'d> {
    buf: &'d [u8],
    lay: Layout,
}

impl ReplIndex<'_> {
    /// Entries E.
    pub fn capacity(&self) -> usize {
        self.lay.e
    }
    /// The OR of the live entries' kind bits (u128, D24).
    pub fn kinds(&self) -> u128 {
        let mut b = [0u8; 16];
        if let Some(x) = self.buf.get(self.lay.kinds()..self.lay.kinds() + 16) {
            b.copy_from_slice(x);
        }
        u128::from_le_bytes(b)
    }
    /// The OR of the live zone-move entries' class bits.
    pub fn zq(&self) -> u16 {
        u16_at(self.buf, self.lay.zq())
    }
    /// The per-seat can't-lose mask (CR 104.3a): bit `k` set means seat `k`
    /// cannot lose the game right now, so an SBA loss check may skip it.
    /// Never larger than the seats the live entries would drop a loss for.
    pub fn cant_lose(&self) -> u8 {
        self.buf.get(self.lay.cant_lose()).copied().unwrap_or(0)
    }
    /// Whether some live `class::CANT` entry watches `kind` (CR 614.17c): O(1)
    /// byte test for the four cost-event kinds (`Tap`, `ZoneMove`, `AddCounters`,
    /// `RemoveCounters`) and `DamageDealt`, falling back to `self.kinds()` for any other kind.
    pub fn has_cant(&self, kind: EventKind) -> bool {
        let bit = cant_bit(kind);
        if bit == 0 {
            return self.kinds() & kind.mask() != 0;
        }
        self.buf
            .get(build::counts_at(&self.lay) + 3)
            .is_some_and(|&m| m & bit != 0)
    }
    /// Entry `i`.
    pub fn entry(&self, i: usize) -> ReplEntry {
        let at = ReplEntry::SIZE * i;
        self.buf
            .get(at..at + ReplEntry::SIZE)
            .map_or(ReplEntry::ZERO, entry_from)
    }
    fn set_at(&self, at: usize) -> Bits {
        self.buf
            .get(at..at + self.lay.set_bytes())
            .map_or(EMPTY, from_bytes)
    }
    /// The live set.
    pub fn live(&self) -> Bits {
        self.set_at(self.lay.live())
    }
    /// Bucket `b`'s entries (03 bucket ids), live ones only.
    pub fn bucket(&self, b: u8) -> Bits {
        if b == bucket::NONE || b as usize >= bucket::MAX {
            return EMPTY;
        }
        let mut s = self.set_at(self.lay.bucket(b as usize));
        let l = self.live();
        for (w, m) in s.iter_mut().zip(l.iter()) {
            *w &= *m;
        }
        s
    }
    /// The first entry of slot `slot`, then [`next`](Self::next) along it.
    pub fn by_object(&self, slot: usize) -> u16 {
        u16_at(self.buf, self.lay.by_object() + 2 * slot)
    }
    /// The entry after `i` of the same slot.
    pub fn next(&self, i: usize) -> u16 {
        u16_at(self.buf, self.lay.next() + 2 * i)
    }
}

/// Pulls the view current and returns it to read (D4: pull-based). Its
/// closure refreshes `ce` and `chars` first, in `w` with `prog` (F6).
pub fn pull<'d, G, D, P, W>(
    g: &G,
    d: &'d mut D,
    prog: &P,
    w: &mut W,
) -> Result<ReplIndex<'d>, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, prog, w, ID)?;
    read(d)
}

/// Reads the view as it stands, without a pull (pull first): a shared
/// borrow, so a reader can hold `chars` beside it (07 "Entry numbering").
pub fn read<D: Buffer + ?Sized>(d: &D) -> Result<ReplIndex<'_>, DeriveError> {
    of_view(&d.view())
}

/// [`read`] of a view already borrowed.
pub fn of_view<'a>(v: &derive::View<'a>) -> Result<ReplIndex<'a>, DeriveError> {
    let lay = Layout::of(v.repl_index.len(), v.s).ok_or(DeriveError::Mismatch)?;
    Ok(ReplIndex {
        buf: v.repl_index,
        lay,
    })
}

/// Entries live in the index as it stands, without a pull (report-only:
/// the peak over a game answers whether E is enough; 0 if the region does
/// not read).
pub fn live_entries<D: Buffer + ?Sized>(d: &D) -> u32 {
    read(d).map_or(0, |i| count(&i.live()))
}

/// Pulls the view current without reading it.
pub fn refresh_only<G, D, P, W>(g: &G, d: &mut D, prog: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, prog, w, ID)
}

/// Whether `repl_index` in `d` obeys 07's pinned order (D17).
pub fn numbering_in_order<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &D,
    prog: &dyn Program,
) -> bool {
    let Ok(idx) = read(d) else { return false };
    let (v, f, live) = (d.view(), g.facts(), idx.live());
    let copies = crate::chars::copies(v.ce_orders);
    let grants = yard_grant::collect(prog, &f, (v.chars, copies));
    let given = given::Given::of(prog, (v.chars, v.chars_spill), f.n);
    let (n, mut i, mut prev, mut prev_sh) = (count(&live) as usize, 0, None::<u16>, None::<u16>);
    if !(0..n).all(|j| has(&live, j)) {
        return false;
    }
    while i < n && idx.entry(i).shield == NIL {
        let src = idx.entry(i).source;
        let r = ObjRef::from_u32(src);
        let step = f
            .slots
            .get(usize::from(r.slot))
            .filter(|s| s.incarnation == r.incarnation && prev.is_none_or(|p| r.slot > p))
            .and_then(|s| {
                let si = usize::from(r.slot);
                let own = build::piled_defs(prog, (copies, f.patches), s, v.chars, si);
                let vis = build::visible(prog, &f, v.chars, si, s) && skip_step::enabled(prog);
                let skips = vis
                    .then(|| skip_step::piled_defs(prog, (copies, f.patches), s, v.chars, si))
                    .into_iter()
                    .flatten();
                let g = yard_grant::def_for(&grants, v.chars, si, s);
                let given = given::defs(given, s, si);
                same::slot_step(own, skips, g.into_iter().chain(given), s, &idx, (n, i), src)
            });
        let Some(step) = step else { return false };
        (i, prev) = (i + step, Some(r.slot));
    }
    (i..n).all(|j| {
        let sh = idx.entry(j).shield;
        sh != NIL && prev_sh.replace(sh).is_none_or(|p| sh > p)
    })
}

/// Bit in the `cant_kinds` summary byte (`build::counts_at(&lay) + 3`) for
/// each event kind whose cost-legality checks look only for `class::CANT`
/// entries (CR 614.17b); `0` for any other kind.
const fn cant_bit(kind: EventKind) -> u8 {
    match kind {
        EventKind::Tap => 1 << 0,
        EventKind::ZoneMove => 1 << 1,
        EventKind::AddCounters => 1 << 2,
        EventKind::RemoveCounters => 1 << 3,
        EventKind::DamageDealt => 1 << 4,
        _ => 0,
    }
}

struct Build<'b> {
    buf: &'b mut [u8],
    lay: Layout,
    n: usize,
    kinds: u128,
    zq: u16,
    cant_kinds: u8,
    grants: yard_grant::YardGrants,
}

impl Build<'_> {
    fn set_bit(&mut self, at: usize, i: usize) {
        if let Some(x) = self.buf.get_mut(at + i / 8) {
            *x |= 1 << (i % 8);
        }
    }

    /// Adds `e` for slot `slot` (or none). A full index is a capacity
    /// stall the caller sees, never a dropped entry (07 "Failure modes").
    fn add(&mut self, e: &ReplEntry, zq: u16, slot: Option<usize>) -> Result<(), DeriveError> {
        if self.n >= self.lay.e {
            return Err(DeriveError::Capacity(ID));
        }
        let i = self.n;
        self.n += 1;
        if let Some(x) = self
            .buf
            .get_mut(ReplEntry::SIZE * i..ReplEntry::SIZE * (i + 1))
        {
            x.copy_from_slice(&entry_bytes(e));
        }
        self.set_bit(self.lay.live(), i);
        let Some(kind) = EventKind::from_u8(e.kind) else {
            return Ok(());
        };
        self.kinds |= kind.mask();
        if e.class() == class::CANT {
            self.cant_kinds |= cant_bit(kind);
        }
        if matches!(kind, EventKind::ZoneMove) {
            self.zq |= zq;
            for c in 0..ZoneClass::COUNT as u8 {
                if zq & (1 << c) != 0 {
                    let cl = ZoneClass::from_u8(c).unwrap_or(ZoneClass::Other);
                    let b = bucket::id(kind, cl) as usize;
                    self.set_bit(self.lay.bucket(b), i);
                }
            }
        } else {
            let b = bucket::id(kind, ZoneClass::Enter);
            if b != bucket::NONE {
                self.set_bit(self.lay.bucket(b as usize), i);
            }
        }
        if let Some(s) = slot {
            let head = u16_at(self.buf, self.lay.by_object() + 2 * s);
            put_u16(self.buf, self.lay.next() + 2 * i, head);
            put_u16(self.buf, self.lay.by_object() + 2 * s, i as u16);
        }
        Ok(())
    }
}

/// Entry `def` of a source at `source`.
pub fn entry_of(def: &ReplDef, source: u32, shield: u16) -> ReplEntry {
    let mut e = ReplEntry {
        source,
        routine: def.routine,
        affected_filter: def.affected,
        source_filter: def.source,
        kind: def.kind.entry_byte(),
        qualifier: def.qualifier,
        bits_class: 0,
        reserve: 0,
        shield,
    };
    e.set_class(chance::build_class(def));
    e.set_flags(everywhere::entry_flags(def));
    e
}

/// Entry `e` as one of component `nth` of its source, 0 for the top (CR 702.140e): [`face_of`] reads it.
#[inline]
pub fn of_component(e: ReplEntry, nth: u8) -> ReplEntry {
    ReplEntry { reserve: nth, ..e }
}

/// The card and face that entry `e`, sourced by the permanent `slot` in `si`, is of: a copy's is the
/// copied face (CR 707.2), a merged permanent's the component the entry names (CR 702.140e).
pub fn face_of(
    prog: &dyn Program,
    (copies, patches): (bool, &[gx_state::store::d11_copy_faces::Patch]),
    (slot, ch, si): (
        &gx_state::store::d01_store_identity_zones::Slot,
        &[u8],
        usize,
    ),
    e: &ReplEntry,
) -> Option<(u16, u8)> {
    crate::chars::ability_faces(prog, (copies, patches), slot, ch, si).nth(e.reserve.into())
}

/// The event kind prevention shields and damage replacements listen on: the
/// damage itself, `DamageDealt`, probed before its results are staged (CR
/// 120.4b, 615; 07 "Damage").
pub const DAMAGE_KIND: EventKind = EventKind::DamageDealt;

/// The shield entry of a row: prevention of damage to its recipient, an
/// object or a seat (CR 615.7); [`routine::SHIELD`] prevents up to the row's
/// remaining amount. `SHIELD_SOURCE` / `SHIELD_SOURCE_ANY` key on `Shield::source`.
fn shield_def(source_filter: u16) -> ReplDef {
    let (affected, source) = match filter::shield_code(source_filter) {
        filter::SHIELD_SOURCE => (filter::SELF, filter::SHIELD_SOURCE),
        filter::SHIELD_SOURCE_ANY => (filter::ANY, filter::SHIELD_SOURCE),
        _ => (filter::SELF, filter::ANY),
    };
    ReplDef {
        kind: DAMAGE_KIND,
        zq: 0,
        qualifier: 0,
        class: class::OTHER,
        flags: flags::PREVENTION | flags::RULES,
        routine: routine::code(routine::SHIELD, 0),
        affected,
        source,
    }
}

/// The regeneration shield entry of a row (`shield_flag::REGENERATION`):
/// replaces destruction (`ZoneMove` cause `Destroy`) of its recipient
/// (CR 614.8, 701.19; [`routine::REGENERATE`]).
fn regen_def() -> ReplDef {
    ReplDef {
        kind: EventKind::ZoneMove,
        zq: ZoneClass::Die.bit(),
        qualifier: qual::DESTROYED,
        class: class::OTHER,
        flags: flags::RULES,
        routine: routine::code(routine::REGENERATE, 0),
        affected: filter::SELF,
        source: filter::ANY,
    }
}
