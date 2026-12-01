//! `gx-view::trig_index`: kind-mask buckets for triggered abilities.
//!
//! Design: [08-triggers.md](../../../docs/hld/08-triggers.md) ("Data",
//! "Incremental behaviour"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The view lives in `derived` (D1) in the same parts as `repl_index` (08
//! "Data"): E = S/2 entries of 16 bytes (`TrigEntry`, generated from
//! `08-trig-entry.toml`), an E-bit `live` set, one E-bit set per bucket id
//! (03 "Bucket keys"), the u128 kind mask (D24), the u16 zone-move class
//! mask, `by_object` per slot and `next` per entry.
//!
//! Sources: every battlefield slot whose definition carries triggered
//! abilities (a phased-out or face-down one has none, CR 702.26b, 708.2a),
//! and every used delayed record of the store (CR 603.7; D1: the index is
//! rebuilt from them). A source's triggered abilities are its program rows
//! (`Program::trigger`, compiled from card text; [`program_entry`] maps each
//! to its bucket key), or for a reserved stub card id the hand-built
//! definitions of [`stub`], as `repl_index::stub` does for replacements. A
//! state entry (CR 603.8) carries [`flags::STATE`] and no kind: it is live
//! but in no bucket.
//!
//! A refresh is a full rebuild; subject filters and conditions run at
//! observe time (gx-core `trigger`). A full index is
//! [`DeriveError::Capacity`], never a dropped entry (08 "Cost and allocation").

use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, ViewId, Work,
};
use gx_prog::spell::{MAX_TRIGGERS, On, Trigger};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{EventKind, bucket};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, ZoneClass, status};

mod hear;
pub mod rows;
pub use hear::may_hear;
use rows::set_from_bytes;

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::TrigIndex;

/// Slot facets an entry's presence reads (08 "Read-sets and write-sets").
pub const SLOT_INPUTS: FacetSet =
    facet::ZONE | facet::INCARNATION | facet::CHARS_BASE | facet::PHASING | facet::FACE_DOWN;

/// This view's owed set (gx-state `OWED_READS`).
const OWED: usize = 0;

/// Store-wide inputs: the delayed records (stamp only; no seat dirty bit).
pub const SEAT_INPUTS: FacetSet = facet::DELAYED;

/// The most entries a `trig_index` holds: E = S/2 at the eight-seat layout
/// (640 at S = 1,280; 08 "Data").
pub const MAX_E: usize = gx_state::store::n8::S / 2;

/// An E-bit set, E at most [`MAX_E`].
pub type Bits = [u64; MAX_E.div_ceil(64)];

/// The empty set.
pub const EMPTY: Bits = [0; MAX_E.div_ceil(64)];

/// "None" in `by_object`, `next` and an entry's `row`.
pub const NIL: u16 = 0xFFFF;

/// The `kind` byte of a state entry: no event kind (08 "Bucket keys").
pub const NO_KIND: u8 = 0xFF;

/// The high bit of an entry's or pending row's `ability`: a delayed record
/// (low bits its row) or a reflexive routine (08-pending.toml).
pub const ABILITY_RECORD: u16 = 0x8000;

/// `TrigEntry.flags` (08-trig-entry.toml).
pub mod flags {
    /// Matched in phase 2 against the pre-batch state (CR 603.10a).
    pub const LOOK_BACK: u8 = 1;
    /// "One or more": once per event batch (CR 603.2c).
    pub const BATCH: u8 = 2;
    /// "You may" (CR 603.5).
    pub const OPTIONAL: u8 = 4;
    /// From a delayed record (CR 603.7).
    pub const DELAYED: u8 = 8;
    /// A state trigger (CR 603.8).
    pub const STATE: u8 = 16;
    /// "This ability triggers only once each turn" (CR 603.2h).
    pub const ONCE_EACH_TURN: u8 = 32;
    /// A delayed trigger that fires once and ends (CR 603.7b).
    pub const ONCE: u8 = 64;
}

/// Subject filter bits, tested at observe against the event's subject
/// (`chars`, pre-batch for look-back entries). 0 = any.
pub mod filter {
    /// The subject is a creature (CR 302).
    pub const CREATURE: u16 = 1;
    /// The subject is not the source ("another").
    pub const OTHER: u16 = 2;
    /// The subject's controller is the source's controller ("you control").
    pub const YOURS: u16 = 4;
    /// The subject is the source ("this creature").
    pub const SELF: u16 = 8;
    /// The event's seat is the source's controller ("your upkeep", "you gain").
    pub const YOUR_SEAT: u16 = 16;
    /// A program row: the observe step tests the subject with the program's
    /// trigger (`Program::trigger_by_routine` of the entry's `ability`).
    pub const PROGRAM: u16 = 0x8000;
}

/// Built-in condition routines (CR 603.4 intervening "if", 603.8 states),
/// standing in for program routines until gx-prog carries them.
pub mod condition {
    /// No condition.
    pub const NONE: u16 = 0;
    /// "If you have 10 or more life."
    pub const LIFE_10: u16 = 1;
    /// "You control no creatures" (a state, CR 603.8).
    pub const NO_CREATURES: u16 = 2;
}

/// The type bit of "creature" in the `chars` signature (02-signature bit order).
pub const TYPE_CREATURE: u16 = 1 << 3;

/// One triggered ability of a card: an entry without its source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TrigDef {
    /// The event kind it listens to, or `None` for a state trigger.
    pub kind: Option<EventKind>,
    /// For `ZoneMove`: the zone-move classes, one bit per [`ZoneClass`].
    pub zq: u16,
    /// For `StepBegin`: the step id + 1 (0 = any step); otherwise 0.
    pub qualifier: u8,
    /// Its [`filter`] bits.
    pub subject: u16,
    /// Its [`condition`].
    pub condition: u16,
    /// Its [`flags`].
    pub flags: u8,
    /// What it does at resolution: a stub effect code (gx-core `trigger::effect`).
    pub effect: u16,
}

/// Hand-built triggered abilities keyed by card id, beside
/// `repl_index::stub`; ids from [`stub::FIRST`] to [`stub::LAST`].
pub mod stub {
    use super::{TrigDef, condition, filter, flags};
    use gx_state::event::EventKind as K;
    use gx_state::zone::ZoneClass;

    /// Effect codes (gx-core `trigger::effect`).
    pub mod effect {
        /// Each opponent loses 1 life.
        pub const DRAIN_1: u16 = 1;
        /// You gain 1 life.
        pub const GAIN_1: u16 = 2;
        /// Draw a card.
        pub const DRAW_1: u16 = 3;
    }

    /// The first reserved trigger stub id.
    pub const FIRST: u16 = 0xFE00;
    /// "Whenever a creature dies, each opponent loses 1 life."
    pub const DEATH_WATCH: u16 = 0xFE00;
    /// "Whenever another creature you control dies, each opponent loses 1 life."
    pub const OWN_DEATH_WATCH: u16 = 0xFE01;
    /// "At the beginning of your upkeep, you gain 1 life."
    pub const UPKEEP_GAIN: u16 = 0xFE02;
    /// "At the beginning of your upkeep, if you have 10 or more life, draw a card."
    pub const UPKEEP_IF_TEN: u16 = 0xFE03;
    /// "Whenever a creature enters, you gain 1 life."
    pub const ENTER_WATCH: u16 = 0xFE04;
    /// "When you control no creatures, draw a card" (a state trigger).
    pub const NO_CREATURES: u16 = 0xFE05;
    /// "Whenever one or more creatures die, you gain 1 life."
    pub const BATCH_DEATH_WATCH: u16 = 0xFE06;
    /// A vanilla creature (no triggered ability), for boards.
    pub const VANILLA: u16 = 0xFE07;
    /// The last reserved trigger stub id.
    pub const LAST: u16 = 0xFE0F;

    const fn on(kind: K, subject: u16, effect: u16) -> TrigDef {
        TrigDef {
            kind: Some(kind),
            zq: 0,
            qualifier: 0,
            subject,
            condition: condition::NONE,
            flags: 0,
            effect,
        }
    }
    const DIES: u16 = 1 << ZoneClass::Die as u16;
    const UPKEEP: u8 = 1 + 1;

    const DEATH_WATCH_DEFS: [TrigDef; 1] = [TrigDef {
        zq: DIES,
        flags: flags::LOOK_BACK,
        ..on(K::ZoneMove, filter::CREATURE, effect::DRAIN_1)
    }];
    const OWN_DEATH_WATCH_DEFS: [TrigDef; 1] = [TrigDef {
        zq: DIES,
        flags: flags::LOOK_BACK,
        ..on(
            K::ZoneMove,
            filter::CREATURE | filter::OTHER | filter::YOURS,
            effect::DRAIN_1,
        )
    }];
    const UPKEEP_GAIN_DEFS: [TrigDef; 1] = [TrigDef {
        qualifier: UPKEEP,
        ..on(K::StepBegin, filter::YOUR_SEAT, effect::GAIN_1)
    }];
    const UPKEEP_IF_TEN_DEFS: [TrigDef; 1] = [TrigDef {
        qualifier: UPKEEP,
        condition: condition::LIFE_10,
        ..on(K::StepBegin, filter::YOUR_SEAT, effect::DRAW_1)
    }];
    const ENTER_WATCH_DEFS: [TrigDef; 1] = [TrigDef {
        zq: 1 << ZoneClass::Enter as u16,
        ..on(K::ZoneMove, filter::CREATURE, effect::GAIN_1)
    }];
    const NO_CREATURES_DEFS: [TrigDef; 1] = [TrigDef {
        kind: None,
        condition: condition::NO_CREATURES,
        flags: flags::STATE,
        ..on(K::ZoneMove, 0, effect::DRAW_1)
    }];
    const BATCH_DEATH_WATCH_DEFS: [TrigDef; 1] = [TrigDef {
        zq: DIES,
        flags: flags::LOOK_BACK | flags::BATCH,
        ..on(K::ZoneMove, filter::CREATURE, effect::GAIN_1)
    }];

    /// The stub card a scenario names, if any.
    pub fn by_name(name: &str) -> Option<u16> {
        Some(match name {
            "Stub Death Watch" => DEATH_WATCH,
            "Stub Own Death Watch" => OWN_DEATH_WATCH,
            "Stub Upkeep Gain" => UPKEEP_GAIN,
            "Stub Upkeep If Ten" => UPKEEP_IF_TEN,
            "Stub Enter Watch" => ENTER_WATCH,
            "Stub No Creatures" => NO_CREATURES,
            "Stub Batch Death Watch" => BATCH_DEATH_WATCH,
            "Stub Vanilla" => VANILLA,
            _ => return None,
        })
    }

    /// The triggered abilities of card `card` (none for a real card yet).
    pub fn defs(card: u16) -> &'static [TrigDef] {
        match card {
            DEATH_WATCH => &DEATH_WATCH_DEFS,
            OWN_DEATH_WATCH => &OWN_DEATH_WATCH_DEFS,
            UPKEEP_GAIN => &UPKEEP_GAIN_DEFS,
            UPKEEP_IF_TEN => &UPKEEP_IF_TEN_DEFS,
            ENTER_WATCH => &ENTER_WATCH_DEFS,
            NO_CREATURES => &NO_CREATURES_DEFS,
            BATCH_DEATH_WATCH => &BATCH_DEATH_WATCH_DEFS,
            _ => &[],
        }
    }

    /// Ability `ability` of card `card`.
    pub fn def(card: u16, ability: u16) -> Option<TrigDef> {
        defs(card).get(ability as usize).copied()
    }
}

/// The zone-move classes of a program trigger's zone change (03 "Bucket
/// keys"): "leaves the battlefield" is every class out of it (CR 603.6c).
const fn zone_classes(on: On) -> u16 {
    const fn b(c: ZoneClass) -> u16 {
        1 << c as u16
    }
    match on {
        On::Enter => b(ZoneClass::Enter),
        On::Die => b(ZoneClass::Die),
        On::Leave => {
            b(ZoneClass::Die)
                | b(ZoneClass::LeaveExile)
                | b(ZoneClass::LeaveHand)
                | b(ZoneClass::LeaveLibrary)
                | b(ZoneClass::LeaveOther)
        }
        On::LeaveToExile => b(ZoneClass::LeaveExile),
        On::LeaveToHand => b(ZoneClass::LeaveHand),
        On::ToGraveyard => b(ZoneClass::Die) | b(ZoneClass::ToGraveyard),
        _ => 0,
    }
}

/// The entry of program trigger `t` of a source at `source`, and its
/// zone-move classes: the bucket key of its event (03), [`flags::LOOK_BACK`]
/// for an event out of the battlefield (CR 603.10a) and [`filter::PROGRAM`]
/// so the observe step tests the subject with the program's row.
pub fn program_entry(t: &Trigger<'_>, source: u32) -> (TrigEntry, u16) {
    let (kind, qualifier) = match t.on {
        On::Enter | On::Die | On::Leave | On::LeaveToExile | On::LeaveToHand | On::ToGraveyard => {
            (EventKind::ZoneMove, 0)
        }
        On::Step(s) => (EventKind::StepBegin, s.saturating_add(1)),
        On::Attacks => (EventKind::DeclareAttacker, 0),
        On::Blocks => (EventKind::DeclareBlocker, 0),
        On::Tapped => (EventKind::Tap, 0),
        // 601.2i: a spell becomes cast at `CastCommitted`, once its
        // targets, X and costs exist; a rolled-back proposal or a copy put
        // on the stack (707.10) emits none (REVIEW-main F2).
        On::Cast => (EventKind::CastCommitted, 0),
        On::Draw => (EventKind::Draw, 0),
        On::GainLife => (EventKind::GainLife, 0),
        On::LoseLife => (EventKind::LoseLife, 0),
        // Appended and unused: no program row has them, and
        // `zone_classes` gives them no bucket.
        On::Damage => (EventKind::DamageDealt, 0),
        On::Discard => (EventKind::ZoneMove, 0),
    };
    let e = TrigEntry {
        source,
        ability: t.effect.routine,
        subject_filter: filter::PROGRAM,
        condition: condition::NONE,
        kind: kind as u8,
        qualifier,
        zones: 0,
        flags: if t.on.looks_back() {
            flags::LOOK_BACK
        } else {
            0
        },
        row: NIL,
    };
    (e, zone_classes(t.on))
}

/// Whether face `face` of card `card` has a triggered ability: a stub's, or
/// a program row's when the program has any ([`Program::has_triggers`], a
/// flag, so a program with none pays one call and no row lookup).
fn has_defs(prog: &dyn Program, (card, face): (u16, u8)) -> bool {
    !stub::defs(card).is_empty() || (prog.has_triggers() && prog.trigger(card, face, 0).is_some())
}

/// Byte offsets of the parts of a region of E = S/2 entries (08 "Data";
/// `gx_state::store::index_bytes` counts the same parts).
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
        let e = s / 2;
        if len == gx_state::store::trig_index_bytes(s) && e <= MAX_E && e.is_multiple_of(8) {
            Some(Self { e, s })
        } else {
            None
        }
    }
    const fn set_bytes(&self) -> usize {
        self.e / 8
    }
    const fn live(&self) -> usize {
        TrigEntry::SIZE * self.e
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
    const fn by_object(&self) -> usize {
        self.zq() + 2
    }
    const fn next(&self) -> usize {
        self.by_object() + 2 * self.s
    }
    const fn state(&self) -> usize {
        self.next() + 2 * self.e
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .and_then(|x| <[u8; 2]>::try_from(x).ok())
        .map_or(NIL, u16::from_le_bytes)
}

fn put_u16(b: &mut [u8], at: usize, v: u16) {
    if let Some(x) = b.get_mut(at..at + 2) {
        x.copy_from_slice(&v.to_le_bytes());
    }
}

fn entry_from(b: &[u8]) -> TrigEntry {
    let w = |i: usize| b.get(i).copied().unwrap_or(0);
    let h = |i: usize| u16::from_le_bytes([w(i), w(i + 1)]);
    TrigEntry {
        source: u32::from_le_bytes([w(0), w(1), w(2), w(3)]),
        ability: h(4),
        subject_filter: h(6),
        condition: h(8),
        kind: w(10),
        qualifier: w(11),
        zones: w(12),
        flags: w(13),
        row: h(14),
    }
}

fn entry_bytes(e: &TrigEntry) -> [u8; 16] {
    let mut o = [0u8; 16];
    o[0..4].copy_from_slice(&e.source.to_le_bytes());
    o[4..6].copy_from_slice(&e.ability.to_le_bytes());
    o[6..8].copy_from_slice(&e.subject_filter.to_le_bytes());
    o[8..10].copy_from_slice(&e.condition.to_le_bytes());
    o[10] = e.kind;
    o[11] = e.qualifier;
    o[12] = e.zones;
    o[13] = e.flags;
    o[14..16].copy_from_slice(&e.row.to_le_bytes());
    o
}

/// A read view of a current `trig_index`.
pub struct TrigIndex<'d> {
    buf: &'d [u8],
    lay: Layout,
}

impl TrigIndex<'_> {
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
    /// Entry `i`.
    pub fn entry(&self, i: usize) -> TrigEntry {
        let at = TrigEntry::SIZE * i;
        self.buf
            .get(at..at + TrigEntry::SIZE)
            .map_or(TrigEntry::ZERO, entry_from)
    }
    fn set_at(&self, at: usize) -> Bits {
        self.buf
            .get(at..at + self.lay.set_bytes())
            .map_or(EMPTY, set_from_bytes)
    }
    /// The live set.
    pub fn live(&self) -> Bits {
        self.set_at(self.lay.live())
    }
    /// Bucket `b`'s live entries (03 bucket ids).
    pub fn bucket(&self, b: u8) -> Bits {
        if b == bucket::NONE || b as usize >= bucket::MAX {
            return EMPTY;
        }
        let mut s = self.set_at(self.lay.bucket(b as usize));
        for (w, m) in s.iter_mut().zip(self.live().iter()) {
            *w &= *m;
        }
        s
    }
    /// Live entries with [`flags::STATE`] (CR 603.8): the build keeps the
    /// count, so the hook before priority reads one word.
    pub fn state_count(&self) -> u16 {
        match u16_at(self.buf, self.lay.state()) {
            NIL => 0,
            n => n,
        }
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

/// Pulls the view current and returns it (D4: pull-based). Its closure
/// refreshes `ce` and `chars` first.
pub fn pull<'d, G, D, P, W>(
    g: &G,
    d: &'d mut D,
    prog: &P,
    w: &mut W,
) -> Result<TrigIndex<'d>, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, prog, w, ID)?;
    read(d)
}

/// Reads the view as it stands, without a pull: the pre-batch index during
/// a batch's phase 3 (08 "Flow": nothing is pulled between phase 2 and the
/// last member's emit).
pub fn read<D: Buffer + ?Sized>(d: &D) -> Result<TrigIndex<'_>, DeriveError> {
    let v = d.view();
    let lay = Layout::of(v.trig_index.len(), v.s).ok_or(DeriveError::Mismatch)?;
    Ok(TrigIndex {
        buf: v.trig_index,
        lay,
    })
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

/// Whether a region of `len` bytes fits S = `s` (derive's check).
pub const fn region_fits(len: usize, s: usize) -> bool {
    Layout::of(len, s).is_some()
}

struct Build<'b> {
    buf: &'b mut [u8],
    lay: Layout,
    n: usize,
    kinds: u128,
    zq: u16,
    state: u16,
}

impl Build<'_> {
    fn set_bit(&mut self, at: usize, i: usize) {
        if let Some(x) = self.buf.get_mut(at + i / 8) {
            *x |= 1 << (i % 8);
        }
    }

    /// Adds `e` (zone-move classes `zq`) for slot `slot`, or none.
    fn add(&mut self, e: &TrigEntry, zq: u16, slot: Option<usize>) -> Result<(), DeriveError> {
        if self.n >= self.lay.e {
            return Err(DeriveError::Capacity(ID));
        }
        let i = self.n;
        self.n += 1;
        if let Some(x) = self
            .buf
            .get_mut(TrigEntry::SIZE * i..TrigEntry::SIZE * (i + 1))
        {
            x.copy_from_slice(&entry_bytes(e));
        }
        self.set_bit(self.lay.live(), i);
        if e.flags & flags::STATE != 0 {
            self.state += 1;
        }
        if let Some(s) = slot {
            let head = u16_at(self.buf, self.lay.by_object() + 2 * s);
            put_u16(self.buf, self.lay.next() + 2 * i, head);
            put_u16(self.buf, self.lay.by_object() + 2 * s, i as u16);
        }
        let Some(kind) = EventKind::from_u8(e.kind) else {
            return Ok(());
        };
        self.kinds |= kind.mask();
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
        Ok(())
    }
}

/// The entry of definition `def` (ability `ability`) of a source at `source`.
pub fn entry_of(def: &TrigDef, source: u32, ability: u16) -> TrigEntry {
    TrigEntry {
        source,
        ability,
        subject_filter: def.subject,
        condition: def.condition,
        kind: def.kind.map_or(NO_KIND, |k| k as u8),
        qualifier: def.qualifier,
        zones: 0,
        flags: def.flags,
        row: NIL,
    }
}

/// The zone-move classes of a delayed record's qualifier row (08
/// "Delayed triggers"; F29): row 0 is every class, row `c + 1` the one
/// class `c` ([`ZoneClass`]). Until gx-prog's qualifier table lands this
/// is the table; the record's byte names a row, never a raw mask.
pub const fn zq_of_row(row: u8) -> u16 {
    let all = (1u32 << ZoneClass::COUNT) - 1;
    match row {
        0 => all as u16,
        r if (r as usize) <= ZoneClass::COUNT => 1 << (r - 1),
        _ => 0,
    }
}

/// Whether slot `si` is a source a rebuild would list: on the battlefield,
/// not phased out or face down, not stripped of its abilities (layer 6),
/// with at least one triggered ability on the face
/// [`crate::chars::ability_face`] names (`copies`: a copy effect exists).
fn lists(facts: &Facts<'_>, prog: &dyn Program, (chars, copies): (&[u8], bool), si: usize) -> bool {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    facts.slots.get(si).is_some_and(|slot| {
        slot.zone == zone::battlefield(facts.n)
            && slot.status & hidden == 0
            && crate::chars::flags_at(chars, si) & crate::chars::ch_flag::LOST_ALL == 0
            && crate::chars::ability_face(copies, slot, chars, si)
                .is_some_and(|f| has_defs(prog, f))
    })
}

/// Whether a rebuild would write the bytes the index holds (08 "Data",
/// quiet refresh): built before, no delayed record moved since
/// ([`derive::TRIG_SEEN`]), and no slot with a dirty input or owed to the
/// view (another view took its bit, or `chars` flipped its abilities) was a
/// source at the last build (its per-object head is set) or is one now. A
/// slot that is not a source costs one test.
fn quiet(r: &Refresh<'_, '_, '_>, lay: Layout) -> bool {
    let dr = &r.parts.dr;
    if r.full || dr.view_generation(derive::TRIG_SEEN) != derive::seen_sum(dr, facet::DELAYED) {
        return false;
    }
    let (buf, ch, f, p) = (&*r.parts.trig_index, &*r.parts.chars, r.facts, r.prog);
    let copies = crate::chars::copies(r.parts.ce_orders);
    !derive::any_owed(dr, SLOT_INPUTS, OWED, |si| {
        u16_at(buf, lay.by_object() + 2 * si) != NIL || lists(f, p, (ch, copies), si)
    })
}

/// derive's refresh: a full rebuild over the battlefield slots and the used
/// delayed records, or none when [`quiet`]. Returns the slots re-tested.
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let s = r.facts.slots.len();
    let lay = Layout::of(r.parts.trig_index.len(), s).ok_or(DeriveError::Mismatch)?;
    if quiet(r, lay) {
        r.parts.dr.take_slots(r.take_slot);
        r.parts.dr.clear_owed(OWED);
        return Ok(0);
    }
    let seen = derive::seen_sum(&r.parts.dr, facet::DELAYED);
    let n = rebuild(r, lay)?;
    derive::set_view_generation(&mut r.parts.dr, derive::TRIG_SEEN, seen);
    r.parts.dr.clear_owed(OWED);
    Ok(n)
}

fn add_program_triggers(
    b: &mut Build<'_>,
    prog: &dyn Program,
    ctl_base: u8,
    (card, face): (u16, u8),
    src: u32,
    si: usize,
) -> Result<(), DeriveError> {
    if !prog.has_triggers() {
        return Ok(());
    }
    let level = if prog.has_class_levels() {
        gx_state::event::emit::class_level(ctl_base)
    } else {
        0
    };
    for k in 0..MAX_TRIGGERS {
        let Some(t) = prog.trigger(card, face, k) else {
            break;
        };
        if level != 0 && level < prog.trigger_min_level(card, face, k) {
            continue;
        }
        let (e, zq) = program_entry(&t, src);
        b.add(&e, zq, Some(si))?;
    }
    Ok(())
}

fn rebuild(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    let (facts, prog) = (r.facts, r.prog);
    let s = facts.slots.len();
    r.parts.trig_index.fill(0);
    // Every per-object head and entry link starts at NIL (0xFFFF: both bytes
    // 0xFF), filled a range at a time.
    const _: () = assert!(NIL == 0xFFFF);
    for (at, n) in [(lay.by_object(), s), (lay.next(), lay.e)] {
        if let Some(x) = r.parts.trig_index.get_mut(at..at + 2 * n) {
            x.fill(0xFF);
        }
    }
    let bf = zone::battlefield(facts.n);
    let mut b = Build {
        buf: r.parts.trig_index,
        lay,
        n: 0,
        kinds: 0,
        zq: 0,
        state: 0,
    };
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let ch = &*r.parts.chars;
    let copies = crate::chars::copies(r.parts.ce_orders);
    for (si, slot) in facts.slots.iter().take(facts.slot_high).enumerate() {
        // An object that lost all its abilities in layer 6 has no triggered
        // ability (CR 613.1f, 603.2; F10), as in `repl_index`.
        if slot.zone != bf || slot.status & hidden != 0 {
            continue;
        }
        if crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0 {
            continue;
        }
        // The face whose abilities it has: a copy's copiable values (CR
        // 707.2, 613.2a), a transformed permanent's back (712.6d).
        let Some((card, face)) = crate::chars::ability_face(copies, slot, ch, si) else {
            continue;
        };
        let src = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        }
        .to_u32();
        for (k, def) in stub::defs(card).iter().enumerate() {
            b.add(&entry_of(def, src, k as u16), def.zq, Some(si))?;
        }
        add_program_triggers(&mut b, prog, slot.ctl_base, (card, face), src, si)?;
    }
    for (row, rec) in facts.delayed.iter().enumerate() {
        if derive::has(facts.delayed_free, row) {
            continue;
        }
        let mut f = flags::DELAYED;
        if rec.flags & 1 != 0 {
            f |= flags::ONCE;
        }
        let e = TrigEntry {
            source: rec.source,
            ability: ABILITY_RECORD | row as u16,
            subject_filter: rec.subject_filter,
            condition: condition::NONE,
            kind: rec.kind,
            qualifier: rec.qualifier,
            zones: 0,
            flags: f,
            row: row as u16,
        };
        let zq = if rec.kind == EventKind::ZoneMove as u8 {
            zq_of_row(rec.qualifier)
        } else {
            0
        };
        b.add(&e, zq, None)?;
    }
    let (kinds, zq, state) = (b.kinds, b.zq, b.state);
    put_u16(r.parts.trig_index, lay.state(), state);
    if let Some(x) = r.parts.trig_index.get_mut(lay.kinds()..lay.kinds() + 16) {
        x.copy_from_slice(&kinds.to_le_bytes());
    }
    put_u16(r.parts.trig_index, lay.zq(), zq);
    r.parts.dr.take_slots(r.take_slot);
    Ok(s as u32)
}
