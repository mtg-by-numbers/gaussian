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
//! abilities (a phased-out one has none, CR 702.26b; a face-down one has
//! none of its printed ones, CR 708.2a, but keeps what layer 6 granted it,
//! CR 708.2), every slot with a granted chain in the `chars` spill pool
//! (CR 113.10, 613.1f: the routine is served by `Program::trigger_by_routine`
//! and the slot is its source, CR 603.3a), and every used delayed record of
//! the store (CR 603.7; D1: the index is rebuilt from them). A source's
//! printed triggered abilities are its program rows (`Program::trigger`,
//! compiled from card text; [`program_entry`] maps each to its bucket key), or
//! for a reserved stub card id the hand-built definitions of [`stub`], as
//! `repl_index::stub` does for replacements. A state entry (CR 603.8) carries
//! [`flags::STATE`] and no kind: it is live but in no bucket.
//!
//! A refresh is a full rebuild; subject filters and conditions run at
//! observe time (gx-core `trigger`). A full index is
//! [`DeriveError::Capacity`], never a dropped entry (08 "Cost and allocation").

use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, ViewId, Work,
};
use gx_prog::spell::{On, Trigger, this};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{EventKind, bucket};
use gx_state::mutant;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, ZoneClass, status};

mod hear;
mod last;
pub use last::{each as removal_each, mode as removal_mode, put_each};
pub mod rows;
pub use hear::may_hear;
pub(crate) use rebuild::grant::is_once_each_turn;
pub use rebuild::grant::{GRANT_TS_MASK, is_grant_row};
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
    ///
    /// On a row of a printed ability (no [`DELAYED`]): it triggers only once for its source (CR 603.2h).
    pub const ONCE: u8 = 64;
    /// A batch trigger whose routine reads `ObjSet::EventGroup` (CR 603.2c):
    /// collect matching members in the batch and carry the group to `Resolve`.
    pub const GROUP: u8 = 128;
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
    /// "The stack is empty" (a state, CR 603.8): the stack, and no `ZONE`.
    pub const STACK_EMPTY: u16 = 3;
    /// A program state trigger's own condition (CR 603.8): the row's
    /// `Program::trigger_cond`, read by `gx-core::trigger::check_state`. It
    /// declares no read-set, so it is never gated by the state stamp.
    pub const PROGRAM: u16 = 4;

    /// The facets condition `c` reads (08 "Algorithms"), for the state
    /// check's stamp ([`super::state_seen`]); `None` for a code with no
    /// declared read-set, which is never gated. The controller (`chars`),
    /// the stack and the entry set are common to all and added by the stamp.
    ///
    /// A compiled state condition must declare its read-set here; until it
    /// does, `read_set` is `None` and the compile refuses it with
    /// `engine:state condition read-set`.
    pub const fn read_set(c: u16) -> Option<gx_state::event::facet::FacetSet> {
        use gx_state::event::facet;
        match c {
            NONE => Some(0),
            LIFE_10 => Some(facet::LIFE),
            NO_CREATURES => Some(facet::ZONE | facet::PHASING),
            STACK_EMPTY => Some(facet::STACK),
            _ => None,
        }
    }
}

/// The type bit of "creature" in the `chars` signature (02-signature bit order).
pub const TYPE_CREATURE: u16 = 1 << 3;

/// The mana type a "tapped for mana" row's qualifier carries: colourless
/// (`gx_state::event::mana`, W U B R G C), the one type this shape lowers
/// (CR 106.12a, 106.1b).
pub const MANA_C: u8 = 5;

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

mod classes;
mod stack_rows;
pub mod state_seen;
pub mod stub;
pub use classes::zone_classes;

/// The `this` byte markers of a counters-put row (`gx-compile::layout::counters`
/// carries the same values): `gx-prog` has no `On` for counters, so the row
/// keeps `On::Enter` as an inert carrier and these bits name the event and
/// the counter kind (CR 603.2, 122.1a). On such a row `MINUS`/`ONCE` reuse
/// the damage row's `PER_RECIPIENT` and the batch bit; no counters row is
/// damage or a batch.
pub mod counters {
    /// This event is counters being put, not damage.
    pub const THIS: u8 = 0x10;
    /// Each counter put is an occurrence of its own (CR 603.2c); on a removal
    /// row the bit is one of its mode code's.
    pub const EACH: u8 = 0x04;
    /// The counter is -1/-1; clear for +1/+1 (CR 122.1a).
    pub const MINUS: u8 = 0x20;
    /// "This ability triggers only once each turn" (CR 603.2h).
    pub const ONCE: u8 = 0x40;
}

/// The event kind a "damage is prevented" row hears (CR 615.13): an `Act`.
/// Engine point: it hears every damage dealt instead.
fn prevented_kind() -> EventKind {
    if gx_state::mutant::on("prevented-hears-damage") {
        EventKind::DamageDealt
    } else {
        EventKind::Act
    }
}

/// The entry of program trigger `t` of a source at `source`, and its
/// zone-move classes: the bucket key of its event (03), [`flags::LOOK_BACK`]
/// for an event out of the battlefield (CR 603.10a) and [`filter::PROGRAM`]
/// so the observe step tests the subject with the program's row.
pub fn program_entry(t: &Trigger<'_>, source: u32) -> (TrigEntry, u16) {
    if t.on == On::State {
        return (state_entry(t, source), 0);
    }
    event_entry(t, source)
}

/// The entry of state trigger `t` (CR 603.8): it hears no event, so it is
/// live and in no bucket, and `check_state` tests its row's own condition.
fn state_entry(t: &Trigger<'_>, source: u32) -> TrigEntry {
    TrigEntry {
        source,
        ability: t.effect.routine,
        subject_filter: filter::PROGRAM,
        condition: condition::PROGRAM,
        kind: NO_KIND,
        qualifier: 0,
        zones: 0,
        flags: flags::STATE,
        row: NIL,
    }
}

/// The entry of an event trigger `t`, and its zone-move classes.
/// The `StepBegin` key of an `On::Step(s)` row: the step's index plus 1.
/// Engine point (CR 603.2b): wrong, an upkeep row (1) hears the draw step.
#[inline(always)]
fn step_begin(s: u8) -> u8 {
    if s == 1 && mutant::on("upkeep-read-as-draw") {
        return 3;
    }
    s.saturating_add(1)
}

/// The flags of a row that triggers once a batch, reads its group, or triggers only once each turn
/// (CR 603.2c, 603.2h).
#[inline(always)]
fn grouping(row: u8) -> u8 {
    use gx_prog::spell::this;
    let of = |bit: u8, flag: u8| if row & bit != 0 { flag } else { 0 };
    of(this::BATCH, flags::BATCH)
        | of(this::GROUP, flags::GROUP)
        | of(this::ONCE_EACH_TURN, flags::ONCE_EACH_TURN)
}

/// Whether `t` is a non-self card-destination trigger ("whenever a card / one or more cards is/are
/// put into exile/hand/library").
pub fn is_card_dest(t: &Trigger<'_>) -> bool {
    const CARD_BIT: u128 = 1u128 << (gx_prog::filter::sig::STATUS + gx_prog::filter::status::CARD);
    matches!(t.on, On::ToExile(_) | On::ToHand(_) | On::ToLibrary(_))
        && t.this & gx_prog::spell::this::RELATION_MASK != gx_prog::spell::this::SOURCE
        && (t.filter.clauses.iter())
            .take(usize::from(t.filter.n))
            .any(|cl| cl.mask & CARD_BIT != 0 && cl.want & CARD_BIT != 0)
}

/// [`flags::LOOK_BACK`] of a row that looks back in time (CR 603.10), or none.
fn look_back(t: &Trigger<'_>) -> u8 {
    // Engine point (CR 603.10a): wrong, card-destination rows drop LOOK_BACK.
    let drop_card = mutant::on("card-dest-drops-look-back") && is_card_dest(t);
    if (t.on.looks_back() || rebuild::force_look_back(t))
        && !rebuild::drop_look_back(t)
        && !drop_card
    {
        flags::LOOK_BACK
    } else {
        0
    }
}

/// The event of a permanent that phases out, or in, which looks at it after the event (CR 603.10, 603.10b,
/// 702.26a, 702.26c).
fn phase_kind(on: On) -> EventKind {
    match on {
        // Engine point (CR 603.10b): the row hears a permanent phasing in.
        On::PhasesOut if mutant::on("phases-out-hears-phase-in") => EventKind::PhaseIn,
        On::PhasesOut => EventKind::PhaseOut,
        _ if mutant::on("phases-in-hears-phase-out") => EventKind::PhaseOut,
        _ => EventKind::PhaseIn,
    }
}

/// The bucket of every face change.
const SET_FACE: (EventKind, u8) = (EventKind::SetFace, 0);

/// The qualifier of a row on a `Chance` event: a die for `On::RollsDie`, else a coin flip won.
const fn chance_heard(on: On) -> u8 {
    use crate::repl_index::chance;
    if matches!(on, On::RollsDie) {
        chance::HEARS_DIE
    } else {
        chance::HEARS_FLIP_WON
    }
}

/// The `(EventKind, qualifier)` bucket key of an ordinary `On` trigger (exhaustive over `On`).
fn event_kind(on: On) -> (EventKind, u8) {
    const ZONE: (EventKind, u8) = (EventKind::ZoneMove, 0);
    const ACT: (EventKind, u8) = (EventKind::Act, 0);
    match on {
        // CR 603.6, 702.29c-d (`zone_classes`).
        On::Enter | On::CreatesToken | On::PlaysLand | On::PlaysLandFrom(_) => ZONE,
        On::Die | On::Leave | On::LeaveAlive | On::ToExile(_) | On::LeaveToHand => ZONE,
        On::ToHand(_) | On::ToLibrary(_) | On::LeaveToCommand | On::ToGraveyard => ZONE,
        On::Countered | On::Sacrifice | On::LeaveGraveyard | On::Unattached => ZONE,
        On::Mills | On::Discard => ZONE,
        On::Step(s) => (EventKind::StepBegin, step_begin(s)),
        On::Attacks | On::EntersAttacking => (EventKind::DeclareAttacker, 0),
        On::Blocks => (EventKind::DeclareBlocker, 0),
        On::Tapped => (EventKind::Tap, 0),
        On::Untapped => (EventKind::Untap, 0),
        // 601.2i: a spell becomes cast at `CastCommitted`; a copy (707.10) is `CopyStack`.
        On::Cast => (EventKind::CastCommitted, 0),
        On::CopiesSpell => (EventKind::CopyStack, 0),
        On::Draw => (EventKind::Draw, 0),
        On::GainLife => (EventKind::GainLife, 0),
        On::LoseLife => (EventKind::LoseLife, 0),
        On::Damage => (EventKind::DamageDealt, 0),
        // Engine point (CR 701.27f): wrong, "transforms" hears a tap.
        On::Transforms if mutant::on("transforms-read-as-tapped") => (EventKind::Tap, 0),
        On::Transforms | On::Mutates | On::ClassLevel | On::DayNightChanges => SET_FACE,
        // CR 715.2b, 122.6, 107.14: lore, object counters of one kind, seat energy.
        On::Chapter => (EventKind::AddCounters, crate::sba_cand::counter::LORE),
        On::Counter(k) => (EventKind::AddCounters, k),
        On::GetsEnergy => (EventKind::AddCounters, gx_state::event::counter::ENERGY),
        // Engine point: the bucket also hears a face change.
        On::TurnedFaceUp if mutant::on("face-up-hears-set-face") => SET_FACE,
        On::TurnedFaceUp => (EventKind::TurnFaceUp, 0),
        On::Plotted => (EventKind::LinkSet, 0),
        On::PlayerLoses => (EventKind::SeatLeaves, 0),
        On::PhasesOut | On::PhasesIn => (phase_kind(on), 0),
        On::ControlChange => (EventKind::ControlChange, 0),
        On::DamagePrevented => (prevented_kind(), 0),
        On::BecomesMonstrous | On::CompletesDungeon | On::Designated(_) => {
            (EventKind::Designate, 0)
        }
        On::Shuffles => (EventKind::Shuffle, 0),
        On::WinsFlip | On::RollsDie => (EventKind::Chance, chance_heard(on)),
        On::Attached => (EventKind::Attach, 0),
        // Returned above: a state trigger has no event; the rest are `EventKind::Act`.
        On::State | On::ManifestDread | On::RingTempts | On::CommitsCrime | On::Room => ACT,
        On::OpeningHand(_) | On::Unlock | On::FullyUnlock | On::Unblocked => ACT,
        On::BlockersDeclared | On::BecomesTarget | On::PlayerBecomesTarget => ACT,
        On::Activated(_) | On::Connives | On::ExertAttack | On::Exerts | On::Fights => ACT,
        On::Crewed | On::Expend(_) | On::Dilemma | On::Scries | On::Surveils => ACT,
        On::Proliferates | On::ObjectActs(_) | On::Acts(_) => ACT,
        On::Explores | On::Exploits | On::Amasses => ACT,
    }
}

fn event_entry(t: &Trigger<'_>, source: u32) -> (TrigEntry, u16) {
    let counters = t.on == On::Enter && t.this & counters::THIS != 0;
    // CR 106.12a, 605.1b: a "tapped for mana" row is a `Tap` row the engine
    // runs at once, with the mana type it needs produced as its qualifier.
    let for_mana = t.on == On::Tapped && t.this & gx_prog::spell::this::FOR_MANA != 0;
    let (kind, qualifier) = if counters {
        // CR 122.1a: the counter kind is the row's qualifier; the subject
        // filter is the program row's own filter and `PROGRAM` below.
        last::hears(t.this)
    } else if for_mana {
        (EventKind::Tap, this::qualifier(t.this, MANA_C))
    } else {
        event_kind(t.on)
    };
    let mut f = look_back(t);
    f |= if counters {
        last::flags_of(t.this)
    } else {
        grouping(t.this)
    };
    let e = TrigEntry {
        source,
        ability: t.effect.routine,
        subject_filter: filter::PROGRAM,
        condition: condition::NONE,
        kind: kind.entry_byte(),
        qualifier,
        zones: 0,
        flags: f,
        row: NIL,
    };
    (e, if counters { 0 } else { zone_classes(t.on) })
}

/// Whether face `face` of card `card` has a triggered ability, using a
/// pre-hoisted `has_triggers` (`prog.features().triggers`) flag.
#[inline]
fn has_defs_with(prog: &dyn Program, has_triggers: bool, (card, face): (u16, u8)) -> bool {
    !stub::defs(card).is_empty() || (has_triggers && prog.trigger(card, face, 0).is_some())
}

/// Whether face `face` of card `card` has a triggered ability: a stub's, or
/// a program row's when the program has any (`Features::triggers`, a
/// flag, so a program with none pays one call and no row lookup).
#[inline]
fn has_defs(prog: &dyn Program, (card, face): (u16, u8)) -> bool {
    has_defs_with(prog, prog.features().triggers, (card, face))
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
    /// The u32 state-check stamp, after the count (08 "Data").
    const fn state_seen(&self) -> usize {
        self.state() + 2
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
#[inline(always)]
pub const fn region_fits(len: usize, s: usize) -> bool {
    Layout::of(len, s).is_some()
}

mod rebuild;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use rebuild::{form_counts, reset_form_counts};

/// The entry of definition `def` (ability `ability`) of a source at `source`.
pub fn entry_of(def: &TrigDef, source: u32, ability: u16) -> TrigEntry {
    TrigEntry {
        source,
        ability,
        subject_filter: def.subject,
        condition: def.condition,
        kind: def.kind.map_or(NO_KIND, EventKind::entry_byte),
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

/// Whether slot `si` is a source a rebuild would list, with per-refresh
/// invariants (`bf`, `has_triggers`, `copies`, `pool`) hoisted.
#[inline]
fn lists_fast(
    facts: &Facts<'_>,
    prog: &dyn Program,
    (chars, copies, pool, has_triggers, bf): (&[u8], bool, bool, bool, u8),
    si: usize,
) -> bool {
    let Some(slot) = facts.slots.get(si) else {
        return false;
    };
    if slot.zone == bf {
        if slot.status & status::PHASED_OUT != 0 {
            return false;
        }
        if pool && crate::chars::grants_at(chars, si).1 != 0 {
            return true;
        }
        if slot.status & status::FACE_DOWN != 0 {
            return false;
        }
        if !copies && crate::ce::part::copy_val::patch(slot.base) == 0 {
            if !has_triggers && stub::defs(slot.card).is_empty() {
                return false;
            }
            if slot.face & crate::ce::part::copy_val::PROFILE != 0
                || crate::chars::flags_at(chars, si) & crate::chars::ch_flag::LOST_ALL != 0
            {
                return false;
            }
            let face = crate::chars::printed_face(prog, slot.card, slot.face);
            return has_defs_with(prog, has_triggers, (slot.card, face));
        }
        return crate::chars::flags_at(chars, si) & crate::chars::ch_flag::LOST_ALL == 0
            && crate::chars::ability_faces(prog, (copies, facts.patches), slot, chars, si)
                .any(|f| has_defs_with(prog, has_triggers, f));
    }
    lists_off_bf(
        facts,
        prog,
        (chars, copies, pool, has_triggers, bf),
        si,
        slot,
    )
}

#[cold]
#[inline(never)]
fn lists_off_bf(
    facts: &Facts<'_>,
    prog: &dyn Program,
    (chars, copies, pool, has_triggers, bf): (&[u8], bool, bool, bool, u8),
    si: usize,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
) -> bool {
    // CR 603.10e: a spell on the stack with "when this spell is countered".
    if slot.zone == zone::stack(facts.n) {
        return stack_rows::face(prog, (chars, copies), slot, si)
            .is_some_and(|f| stack_rows::rows(prog, f).next().is_some());
    }
    // CR 113.6b, 702.29c: a card newly put into its owner's graveyard is a
    // source when one of its triggers works there. Engine point: it is not.
    if slot.zone < bf
        && slot.zone % 3 == 2
        && !gx_state::mutant::on("graveyard-arrival-not-a-source")
    {
        return hear::yard_source(prog, slot);
    }
    // CR 113.6b, 903.6: a card newly put into the command zone is a source
    // when one of its triggers works there; an emblem's rows are its own.
    if slot.zone == zone::command(facts.n) && !crate::emblem::functions(slot, prog, facts.n) {
        return hear::command_source(prog, slot);
    }
    // CR 113.6b: a card newly exiled is a source when one of its triggers works there.
    if slot.zone == zone::exile(facts.n) {
        return hear::exile_source(prog, slot);
    }
    crate::emblem::functions(slot, prog, facts.n)
        && slot.status & status::PHASED_OUT == 0
        && ((pool && crate::chars::grants_at(chars, si).1 != 0)
            || (slot.status & status::FACE_DOWN == 0
                && crate::chars::flags_at(chars, si) & crate::chars::ch_flag::LOST_ALL == 0
                && crate::chars::ability_faces(prog, (copies, facts.patches), slot, chars, si)
                    .any(|f| has_defs_with(prog, has_triggers, f))))
}

/// Whether any slot with a dirty input or owed to the view (another view took
/// its bit, or `chars` flipped its abilities) was a source at the last build
/// (its per-object head is set) or is one now.
fn slots_moved(r: &Refresh<'_, '_, '_>, lay: Layout) -> bool {
    let (buf, ch, f, p) = (&*r.parts.trig_index, &*r.parts.chars, r.facts, r.prog);
    let copies = crate::chars::copies(r.parts.ce_orders);
    // A slot that gained or lost a granted list is a source either way, so
    // the pool's header and the slot's count are part of the test.
    let pool = crate::chars::granted_high_water(&*r.parts.chars_spill) != 0;
    let has_triggers = p.features().triggers;
    let bf = zone::battlefield(f.n);
    let by_obj = buf
        .get(lay.by_object()..lay.by_object() + 2 * f.slots.len())
        .unwrap_or(&[])
        .as_chunks::<2>()
        .0;
    derive::any_owed(&r.parts.dr, SLOT_INPUTS, OWED, |si| {
        let head = by_obj.get(si).map_or(NIL, |b| u16::from_le_bytes(*b));
        head != NIL || lists_fast(f, p, (ch, copies, pool, has_triggers, bf), si)
    })
}

/// derive's refresh: quiet when nothing moved, else the cheapest of three
/// rebuild forms (`full`, `slots`, `delayed`). Returns the slots re-tested.
#[inline(never)]
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let s = r.facts.slots.len();
    let lay = Layout::of(r.parts.trig_index.len(), s).ok_or(DeriveError::Mismatch)?;
    let seen = derive::seen_sum(&r.parts.dr, facet::DELAYED);
    let delayed_moved = r.full || r.parts.dr.view_generation(derive::TRIG_SEEN) != seen;
    let moved = !r.full && slots_moved(r, lay);
    if !delayed_moved && !moved {
        r.parts.dr.take_slots_for(r.take_slot, OWED);
        r.parts.dr.clear_owed(OWED);
        return Ok(0);
    }
    let n = rebuild::rebuild(r, lay, moved)?;
    derive::set_view_generation(&mut r.parts.dr, derive::TRIG_SEEN, seen);
    r.parts.dr.clear_owed(OWED);
    Ok(n)
}
