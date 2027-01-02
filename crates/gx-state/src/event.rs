//! `gx-state::event`: event kinds, write-sets, emit, event batches.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! This module holds the 16-byte event row (`Event`, generated from
//! `docs/hld/layouts/03-event.toml` into `store::d03_events_journal`), its
//! typed constructors, the generated catalogue (`EventKind`, `WRITES`, facets)
//! and the kind masks 07 and 08 cite; `emit`, its folds, event batches and
//! rollback ([`emit`](mod@emit)); the facet-to-field map ([`verify`]); the
//! bucket keys of 07 and 08 ([`bucket`]).

// Event kinds, write-sets, facets and chars fields from docs/hld/spec/
// (tools/gen/events.py); generated at build time, never committed.
include!(env!("GX_GEN_EVENTS"));

pub mod bytes;
pub mod emit;
pub mod plan_entry;
pub mod verify;

pub use emit::{
    DerivedRegions, EmitDerived, EmitError, EmitStore, FOLDED, Guard, Regions, RegionsRef,
    close_mark, commit_guard, emit, emit_batch, emit_control, guard, keep, mana, next_batch,
    open_mark, rollback, stack_word, undo_guard,
};

/// The 16-byte event row (03 "Data"), generated from `docs/hld/layouts/03-event.toml`.
pub use crate::store::d03_events_journal::Event;

/// Seat value meaning "no seat" in the row's 4-bit `seat` field (03-event layout).
pub const SEAT_NONE: u8 = 15;

/// At most this many ordinary kinds, those not reserved-for-deferred (D24): ordinals
/// 0 to 95 and `EventKind::ORDINARY_HIGH` (104 to 119).
pub const MAX_USED: u32 = 112;

/// Kind masks that 07 and 08 cite (03 "Bucket keys"); each is a `u128` of kind bits.
pub mod kinds {
    use super::EventKind as K;

    /// Every `ZONE` writer: `ZoneMove`, `Draw`, `PushSpell`, `PushAbility`,
    /// `PopStack`, `CopyStack`.
    pub const K_ZONE: u128 = K::ZoneMove.mask()
        | K::Draw.mask()
        | K::PushSpell.mask()
        | K::PushAbility.mask()
        | K::PopStack.mask()
        | K::CopyStack.mask();
    /// `MarkDamage`, `DamageDealt`, `LoseLife` (with a source).
    pub const K_DAMAGE: u128 = K::MarkDamage.mask() | K::DamageDealt.mask() | K::LoseLife.mask();
    /// `GainLife`, `LoseLife`.
    pub const K_LIFE: u128 = K::GainLife.mask() | K::LoseLife.mask();
    /// `AddCounters`, `RemoveCounters`.
    pub const K_COUNTERS: u128 = K::AddCounters.mask() | K::RemoveCounters.mask();
    /// `DeclareAttacker`, `DeclareBlocker`, `RemoveFromCombat`, `CombatSnap`,
    /// `ReselectAttack` (03 "Event groups"; F27).
    pub const K_COMBAT: u128 = K::DeclareAttacker.mask()
        | K::DeclareBlocker.mask()
        | K::RemoveFromCombat.mask()
        | K::CombatSnap.mask()
        | K::ReselectAttack.mask();
    /// `TurnBegin`, `StepBegin`, `StepEnd`.
    pub const K_TURN: u128 = K::TurnBegin.mask() | K::StepBegin.mask() | K::StepEnd.mask();
    /// `CastCommitted`, `PushAbility`.
    pub const K_CAST: u128 = K::CastCommitted.mask() | K::PushAbility.mask();
    /// `TurnFaceUp`, `TurnFaceDown`, `SetFace`.
    pub const K_FACE: u128 = K::TurnFaceUp.mask() | K::TurnFaceDown.mask() | K::SetFace.mask();
    /// The frame events, journalled by `Full` only (D17).
    pub const K_FRAME: u128 = K::FramePush.mask() | K::FramePop.mask() | K::FrameSet.mask();
}

/// This-turn tally ids: the index into a seat's `history` row (01 ledger,
/// `history: [[u16; 64]; N]`), and the facet each id belongs to (03 names
/// `LIFE_TALLY`, `DRAW_TALLY`, `CAST_TALLY`, `TALLY` and `HISTORY` but gives
/// them no ids; these are this module's).
pub mod tally {
    use super::facet::{self, FacetSet};
    /// Life gained this turn (`GainLife`, CR 119.9 counts).
    pub const LIFE_GAINED: usize = 0;
    /// Life lost this turn (`LoseLife`).
    pub const LIFE_LOST: usize = 1;
    /// Cards drawn this turn (`Draw`, CR 121).
    pub const DRAWS: usize = 2;
    /// Spells cast this turn (`CastCommitted`).
    pub const CASTS: usize = 3;
    /// Commander casts (CR 903.8).
    pub const COMMANDER_CASTS: usize = 4;
    /// Creatures this seat owned that died this turn: put into a graveyard
    /// from the battlefield (CR 700.4); a token counts (CR 111.7, 704.5d).
    /// The fold cannot see types: gx-core's `act` writes it with a `Tally`
    /// row beside the move (D-M1P-TALLY2).
    pub const CREATURES_DIED: usize = 5;
    /// Damage dealt to this seat as a player this turn, the amount summed and
    /// saturating (CR 120.3a).
    pub const DAMAGE_TAKEN: usize = 6;
    /// Nonland permanents that entered the battlefield under this seat's
    /// control this turn, one each (CR 110.1, 205.2a); written as
    /// `CREATURES_DIED` is (D-M1P-TALLY2).
    pub const NONLAND_ENTERED: usize = 7;
    /// The first of the open ids the `Tally` kind may write; below it, it
    /// writes only `CREATURES_DIED` and `NONLAND_ENTERED`.
    pub const FIRST: usize = 8;
    /// The first id no turn's start clears: what the row keeps of earlier turns (CR 500.1,
    /// `gx_prog::spell::tally::Kept`). A `Tally` row of one of these sets it, and adds nothing.
    pub const HISTORY_FROM: usize = 60;
    /// Ids per seat.
    pub const COUNT: usize = 64;

    /// The facet of tally `id`.
    pub const fn facet_of(id: usize) -> FacetSet {
        match id {
            LIFE_GAINED | LIFE_LOST => facet::LIFE_TALLY,
            DRAWS => facet::DRAW_TALLY,
            CASTS | COMMANDER_CASTS => facet::CAST_TALLY,
            CREATURES_DIED..=NONLAND_ENTERED | FIRST..COUNT => facet::TALLY,
            _ => facet::ALL,
        }
    }
}

/// `PushAbility`'s kind (events.toml payload `flags`) and the bit it leaves
/// on the new stack object's `cast_flags` (01 slot, a `stack` field an
/// ability object does not otherwise use): an activated ability (CR 602.2)
/// is told from a triggered one (603.3), whose intervening "if" is checked
/// again on resolution (603.4) and whose `stack_ability` is a trigger index.
pub mod push_ability {
    /// The event's `flags` bit: the pushed object is an activated ability.
    pub const ACTIVATED_FLAG: u8 = 1;
    /// The stack object's `cast_flags` bit for an activated ability.
    pub const ACTIVATED: u16 = 1 << 15;
    /// The event's `flags` bit: the pushed object is a triggered ability
    /// compiled from card text (08 "Compiled triggered abilities"): its
    /// `stack_ability` is a routine id, not a stub's ability index.
    pub const PROGRAM_FLAG: u8 = 2;
    /// The stack object's `cast_flags` bit for a compiled triggered ability.
    pub const PROGRAM: u16 = 1 << 14;
    /// On an ability object (activated or triggered), the `cast_flags` bits
    /// that hold its source's LKI row + 1 (0 none); on a triggered ability
    /// `cast_x` holds its subject's row + 1. `TriggerPut` and `SourceLki`
    /// hand the references over and `PopStack` releases them (D17, CR
    /// 113.7a, 608.2h).
    pub const LKI_MASK: u16 = 0x1FFF;
}

/// An `AddCounters` row also carries the source object that puts them in `b`
/// (0 if none) and, on an object, the putting seat in `seat` (CR 122.6).
///
/// Seat counter ids: `AddCounters` and `RemoveCounters` on a seat (`seat` set,
/// `SEAT_COUNTERS`; glossary: poison, rad, energy, experience, tickets). Object counter ids are the
/// program's counter kinds, 1 to 255; 0 is an empty cell.
pub mod counter {
    use crate::store::d01_store_identity_zones::{Seat, SeatFacts};

    /// Poison (CR 122.1f).
    pub const POISON: u8 = 1;
    /// Rad (CR 122.1i).
    pub const RAD: u8 = 2;
    /// Energy (CR 122.1g).
    pub const ENERGY: u8 = 3;
    /// Experience (CR 122.1), no rules meaning of its own. It is saved in the seat's facts
    /// (`gx_state::facts::id::EXPERIENCE`), not in the seat record.
    pub const EXPERIENCE: u8 = 4;
    /// Tickets (CR 107.17), which pay for stickers; saved in the seat's facts too (`id::TICKETS`).
    pub const TICKETS: u8 = 5;
    /// Every kind of counter a player can have here (CR 122.1), as proliferate walks them.
    pub const SEAT_KINDS: [u8; 5] = [POISON, RAD, ENERGY, EXPERIENCE, TICKETS];
    /// Ids from here up are keyword counters (CR 122.1b): each goes to the
    /// counter spill pool with a CR 613.7c timestamp (01, 06), never inline.
    pub const KEYWORD_FROM: u8 = 0x80;
    /// Ids from here up are kinds with no rules meaning again (CR 122.1); 0xFF stays
    /// free, the filters' "any kind" (`gx_prog::filter::atom::ANY_COUNTER`).
    pub const KEYWORD_TO: u8 = 0xB0;

    /// Whether `id` is a keyword counter's (CR 122.1b).
    #[inline(always)]
    pub const fn is_keyword(id: u8) -> bool {
        id >= KEYWORD_FROM && id < KEYWORD_TO
    }

    /// How many counters of kind `id` seat `s` has (CR 122.1), of the seat records and the seat
    /// facts: the one reader of a player's counters. A kind no player has reads 0.
    pub fn of_seat(seats: &[Seat], facts: &[SeatFacts], s: usize, id: u8) -> u16 {
        // Engine point (CR 122.1): wrong, a player's experience counters are read of the next.
        let of = s + usize::from(crate::mutant::on("experience-of-the-next-player"));
        match (seats.get(s), id) {
            (Some(c), POISON) => c.poison,
            (Some(c), RAD) => c.rad,
            (Some(c), ENERGY) => c.energy,
            (Some(_), EXPERIENCE) => facts.get(of).map_or(0, |f| f.experience),
            (Some(_), TICKETS) => facts.get(s).map_or(0, |f| f.tickets),
            _ => 0,
        }
    }
}

/// Seat designation ids for `Designate` and `Undesignate` (`c` low byte; the
/// value in bits 8 to 23). Bits 0 to 7 are the seat's `designations` bits.
pub mod designation {
    /// The monarch (CR 726).
    pub const MONARCH: u8 = 0;
    /// The initiative (CR 727).
    pub const INITIATIVE: u8 = 1;
    /// The city's blessing (CR 702.131).
    pub const CITYS_BLESSING: u8 = 2;
    /// An enduring story (CR 702.195b).
    pub const ENDURING_STORY: u8 = 3;
    /// Speed (CR 702.179): the seat's `speed` byte takes the value.
    pub const SPEED: u8 = 8;
    /// The commander pending-return bits of the seat's `cmdr_flags` (13,
    /// 09 "704.6d is edge-triggered"; CR 903.9a): the value is a mask of
    /// commander indexes (bit 0 commander 0, bit 1 commander 1); `Designate`
    /// sets those bits and `Undesignate` clears them.
    pub const CMDR_RETURN: u8 = 9;
    /// The commander marker of an object (`a`, seat `SEAT_NONE`; CR 903.3,
    /// 13, D20): `Designate` with value 1 or 2 marks the card as its owner's
    /// commander 0 or 1 and records its card id in the owner's `cmd_card`;
    /// `Undesignate` clears the marker. Written at setup only (903.6).
    pub const COMMANDER: u8 = 10;
    /// The protector of a battle permanent (`a`, seat `SEAT_NONE`; CR 310.9,
    /// 310.9f, 310.9g): `Designate` with value `seat + 1` (1 to N) sets bits
    /// 2 to 5 of `Slot.cmdr`; `Undesignate` clears them. Transient: reset by
    /// `ZoneMove` (CR 400.7).
    pub const PROTECTOR: u8 = 11;

    // Ids 12 to 45 belong to the facts registry (`crate::facts::id`): the
    // object designations of the facts word and the seat facts (D-ARCH1).
    pub use crate::facts::id::*;
}

/// `CastCommitted`'s `cause`: the zone a spell was cast from (03), as
/// gx-core's zone codes number it. Only the command zone is read here: a
/// commander cast from it adds to its owner's tax count (CR 903.8).
pub mod cast_zone {
    /// The command zone (CR 408, 903.8).
    pub const COMMAND: u8 = 6;
}

/// Dense bucket ids for 07's and 08's indexes (03 "Bucket keys", D5): a key
/// is (kind, qualifier), the qualifier a `ZoneMove`'s zone-move class and
/// empty for every other kind. Only keys an entry can name get a bucket:
/// kinds no listener reads (frame bookkeeping, decisions, the trigger and effect
/// records, a link's end, tallies) and the reserved-for-deferred kinds have none.
pub mod bucket {
    use super::EventKind as K;
    use crate::zone::ZoneClass;

    /// No bucket.
    pub const NONE: u8 = 0xFF;
    /// At most this many buckets (03 "Bucket keys"): the catalogue's count
    /// is `COUNT`, checked below `MAX` at compile time, with room for one per
    /// reserved-for-deferred kind (32) and for the zone-move classes and
    /// listened kinds those landings add; one u8 id.
    pub const MAX: usize = 128;

    /// Kinds with no bucket (besides the reserved-for-deferred ones).
    pub const UNNAMED: u128 = K::FramePush.mask()
        | K::FramePop.mask()
        | K::FrameSet.mask()
        | K::SetDecision.mask()
        | K::ChoiceMade.mask()
        | K::PriorityTo.mask()
        | K::TriggerPend.mask()
        | K::TriggerPut.mask()
        | K::Tally.mask()
        | K::LinkClear.mask()
        | K::DelayedAdd.mask()
        | K::DelayedEnd.mask()
        | K::CeAdd.mask()
        | K::CeEnd.mask()
        | K::ShieldEnd.mask()
        | K::SbaChecked.mask();

    const fn build() -> ([u8; 256], usize) {
        let mut t = [NONE; 256];
        let mut next = 0usize;
        let mut i = 0;
        while i < 128 {
            let bit = 1u128 << i;
            if super::USED & bit != 0 && super::DEFERRED & bit == 0 && UNNAMED & bit == 0 {
                crate::zone::put(&mut t, i, next as u8);
                next += if i == K::ZoneMove as usize {
                    ZoneClass::COUNT
                } else {
                    1
                };
            }
            i += 1;
        }
        (t, next)
    }

    /// The first bucket of each kind (`ZoneMove` owns one per class), or [`NONE`]; an internal
    /// kind (128 up, D5) never has one.
    pub const BASE: [u8; 256] = build().0;
    /// Buckets in use.
    pub const COUNT: usize = build().1;
    const _: () = assert!(COUNT <= MAX);

    /// The bucket of key (kind, class); `class` is read for `ZoneMove` only.
    pub const fn id(kind: K, class: ZoneClass) -> u8 {
        let b = crate::zone::pick(&BASE, kind as usize, NONE);
        if b == NONE {
            NONE
        } else if matches!(kind, K::ZoneMove) {
            b + class as u8
        } else {
            b
        }
    }
}

/// Why a kind catalogue breaks 03's invariants ([`check_catalogue`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CatalogueError {
    /// More than 112 ordinary (not reserved-for-deferred) kinds: a 113th kind (D24).
    TooManyKinds(u32),
    /// A reserved-for-deferred kind below the reserved range or in the ordinary high range.
    DeferredBelowRange(u8),
    /// A kind at 96 to 127, outside the ordinary high range, that is not reserved-for-deferred.
    UnplannedReserved(u8),
    /// A defined kind with an empty write-set.
    EmptyWriteSet(u8),
    /// A write-set at a free ordinal.
    WritesAtFree(u8),
    /// A write-set naming a facet that does not exist (D12).
    UnknownFacet(u8),
    /// `ZONE` without `INCARNATION` (CR 400.7).
    ZoneWithoutIncarnation(u8),
}

/// Checks a kind catalogue against 03's "Invariants and verify": at most 112
/// ordinary kinds (a 113th fails), only reserved-for-deferred kinds at 96 to
/// 127 outside the ordinary high range 104 to 119 and none elsewhere, a non-empty known write-set for every defined kind and none elsewhere,
/// and `ZONE` implies `INCARNATION` (CR 400.7); an internal kind (128 up, `internal` bit
/// `ordinal - 128`) is held to the same write-set rules. The generated catalogue passes
/// at compile time; tests feed broken ones.
pub const fn check_catalogue(
    used: u128,
    deferred: u128,
    internal: u128,
    writes: &[facet::FacetSet; 256],
) -> Result<(), CatalogueError> {
    let ordinary = (used & !deferred).count_ones();
    if ordinary > MAX_USED {
        return Err(CatalogueError::TooManyKinds(ordinary));
    }
    let mut i = 0;
    while i < 128 {
        let bit = 1u128 << i;
        let w = crate::zone::pick(writes, i, 0);
        let high =
            i >= EventKind::ORDINARY_HIGH.0 as usize && i <= EventKind::ORDINARY_HIGH.1 as usize;
        if i >= EventKind::RESERVED_FROM as usize && !high && used & bit != 0 && deferred & bit == 0
        {
            return Err(CatalogueError::UnplannedReserved(i as u8));
        }
        if (i < EventKind::RESERVED_FROM as usize || high) && deferred & bit != 0 {
            return Err(CatalogueError::DeferredBelowRange(i as u8));
        }
        if used & bit != 0 && w == 0 {
            return Err(CatalogueError::EmptyWriteSet(i as u8));
        }
        if used & bit == 0 && w != 0 {
            return Err(CatalogueError::WritesAtFree(i as u8));
        }
        if w & !facet::ALL != 0 {
            return Err(CatalogueError::UnknownFacet(i as u8));
        }
        if w & facet::ZONE != 0 && w & facet::INCARNATION == 0 {
            return Err(CatalogueError::ZoneWithoutIncarnation(i as u8));
        }
        i += 1;
    }
    // An internal kind (D5, ordinals 128 up, `internal` bit `i - 128`): a non-empty known
    // write-set; none at a free internal ordinal.
    while i < 256 {
        let used = internal & (1u128 << (i - 128)) != 0;
        let w = crate::zone::pick(writes, i, 0);
        if used && w == 0 {
            return Err(CatalogueError::EmptyWriteSet(i as u8));
        }
        if !used && w != 0 {
            return Err(CatalogueError::WritesAtFree(i as u8));
        }
        if w & !facet::ALL != 0 {
            return Err(CatalogueError::UnknownFacet(i as u8));
        }
        if w & facet::ZONE != 0 && w & facet::INCARNATION == 0 {
            return Err(CatalogueError::ZoneWithoutIncarnation(i as u8));
        }
        i += 1;
    }
    Ok(())
}

const _: () = assert!(check_catalogue(USED, DEFERRED, INTERNAL_USED, &WRITES).is_ok());

/// Who supplied a random result: the `flags` nibble of `Chance` and `Shuffle` (03).
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceFlag {
    /// The live generator (`rng::Rng`).
    Rng = 0,
    /// A recorded tape (`rng::Tape`).
    Tape = 1,
    /// A search pick (`rng::Search`).
    Search = 2,
}

impl SourceFlag {
    /// The flag with this nibble, if defined.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Rng),
            1 => Some(Self::Tape),
            2 => Some(Self::Search),
            _ => None,
        }
    }
}

/// A `Chance` event's purpose: its `cause` byte (03, row 57), in 03's listing order.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    /// Flip a coin (CR 705).
    Coin = 0,
    /// Roll a die (CR 706).
    Die = 1,
    /// A random choice among n.
    Pick = 2,
    /// The planar die (CR 706.7, deferred in 15).
    Planar = 3,
    /// Random seating.
    Seating = 4,
    /// A reroll of a die (CR 706.8b).
    Reroll = 5,
    /// A random choice that orders hidden cards: a shuffled pile, or cards put under a library in a random order.
    /// No seat is told its value (CR 401.4, 701.24a).
    Order = 6,
}

impl Purpose {
    /// The purpose with this code, if defined.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Coin),
            1 => Some(Self::Die),
            2 => Some(Self::Pick),
            3 => Some(Self::Planar),
            4 => Some(Self::Seating),
            5 => Some(Self::Reroll),
            6 => Some(Self::Order),
            _ => None,
        }
    }
}

/// What a move out of the game says of its object ([`Event::gone`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// Nothing more.
    Plain,
    /// The melded or merged permanent its card becomes part of (CR 701.42, 731.2): an object that entered,
    /// so its incarnation is not 0.
    Part(crate::store::ObjRef),
    /// It lay face down and is revealed: its card number (CR 708.9, 702.143f).
    Revealed(u16),
}

impl Event {
    /// An event of `kind` in batch `batch`, every operand zero and no seat.
    pub const fn new(kind: EventKind, batch: u16) -> Self {
        let mut e = Self::ZERO;
        e.kind = kind as u8;
        e.batch = batch;
        e.set_seat(SEAT_NONE);
        e
    }

    /// The kind, if the `kind` byte names a defined one.
    #[inline]
    pub const fn event_kind(&self) -> Option<EventKind> {
        EventKind::from_u8(self.kind)
    }

    /// The static write-set of this row's kind (0 for an undefined byte).
    pub const fn write_set(&self) -> facet::FacetSet {
        crate::zone::pick(&WRITES, self.kind as usize, 0)
    }

    /// Whether this row sets or clears a seat's commander pending-return bit
    /// (`Designate` or `Undesignate` of [`designation::CMDR_RETURN`] on a seat,
    /// CR 903.9a, 704.6d): it writes only `SEAT_MARKS`, which `emit` bumps
    /// alone, so no view but `sba_cand` goes stale.
    pub const fn marks_only(&self) -> bool {
        (self.kind == EventKind::Designate as u8 || self.kind == EventKind::Undesignate as u8)
            && self.seat() != SEAT_NONE
            && (self.c() & 0xff) as u8 == designation::CMDR_RETURN
    }

    /// The facets this row can write that a listener, a source or a
    /// combatant reads: [`Self::write_set`] less the facets its operands rule
    /// out. `StepBegin` writes `COMBAT` only at the beginning of combat step
    /// (CR 507.1), so any other step's row does not reach a view keyed on
    /// it. `PushSpell` moves a card from outside the battlefield onto the
    /// stack (CR 601.2a): the one slot it writes is no battlefield source,
    /// listener or combatant before or after, and the stack facets it sets
    /// are read of that slot's own `chars` only, so no facet is left (the
    /// commander's 903.9b entry, which the move can add, hears no cast).
    /// `act`'s no-listener and combat tests read it.
    pub const fn may_write(&self) -> facet::FacetSet {
        let w = self.write_set();
        if self.marks_only() {
            facet::SEAT_MARKS
        } else if self.kind == EventKind::StepBegin as u8 && self.c() != emit::combat_begin_step() {
            w & !facet::COMBAT
        } else if self.kind == EventKind::PushSpell as u8 {
            0
        } else {
            w
        }
    }

    /// What operand `b` of a `ZoneMove` out of the game (cause `Cease`) names; `None` for any other row, whose
    /// `b` means something else. Every reader of that operand asks here.
    pub const fn gone(&self) -> Option<Gone> {
        if self.kind != EventKind::ZoneMove as u8 || self.cause != crate::zone::Cause::Cease as u8 {
            return None;
        }
        Some(if self.b == 0 {
            Gone::Plain
        } else if self.b <= 0xFFFF {
            Gone::Revealed(self.b as u16)
        } else {
            Gone::Part(crate::store::ObjRef::from_u32(self.b))
        })
    }

    /// With operand `a` (subject: an ObjRef or record id).
    pub const fn with_a(mut self, a: u32) -> Self {
        self.a = a;
        self
    }

    /// With operand `b` (source, host, recipient, or a signed amount as its bits).
    pub const fn with_b(mut self, b: u32) -> Self {
        self.b = b;
        self
    }

    /// With operand `c` (24 bits; higher bits are dropped).
    pub const fn with_c(mut self, c: u32) -> Self {
        self.set_c(c);
        self
    }

    /// With the `cause` byte.
    pub const fn with_cause(mut self, cause: u8) -> Self {
        self.cause = cause;
        self
    }

    /// With the 4-bit seat.
    pub const fn with_seat(mut self, seat: u8) -> Self {
        self.set_seat(seat);
        self
    }

    /// With the 4-bit flags.
    pub const fn with_flags(mut self, flags: u8) -> Self {
        self.set_flags(flags);
        self
    }

    /// `ZoneMove`: `obj` to the zone and position in `to` (24 bits), by `cause`
    /// (03, "ZoneMove causes"; the one cause type is `zone::Cause`, a u8 on the wire).
    pub const fn zone_move(batch: u16, obj: u32, to: u32, cause: crate::zone::Cause) -> Self {
        Self::new(EventKind::ZoneMove, batch)
            .with_a(obj)
            .with_c(to)
            .with_cause(cause as u8)
    }

    /// `Draw` for `seat`; `obj` is the drawn card, or none from an empty library (CR 121, 704.5b).
    pub const fn draw(batch: u16, seat: u8, obj: u32) -> Self {
        Self::new(EventKind::Draw, batch)
            .with_seat(seat)
            .with_a(obj)
    }

    /// `Tap` of `obj` (CR 701.26).
    pub const fn tap(batch: u16, obj: u32) -> Self {
        Self::new(EventKind::Tap, batch).with_a(obj)
    }

    /// `Untap` of `obj` (CR 701.26).
    pub const fn untap(batch: u16, obj: u32) -> Self {
        Self::new(EventKind::Untap, batch).with_a(obj)
    }

    /// `GainLife`: `seat` gains `n` from `source` (CR 119).
    pub const fn gain_life(batch: u16, seat: u8, n: u32, source: u32) -> Self {
        Self::new(EventKind::GainLife, batch)
            .with_seat(seat)
            .with_b(n)
            .with_a(source)
    }

    /// `LoseLife`: `seat` loses `n` from `source` (CR 119).
    pub const fn lose_life(batch: u16, seat: u8, n: u32, source: u32) -> Self {
        Self::new(EventKind::LoseLife, batch)
            .with_seat(seat)
            .with_b(n)
            .with_a(source)
    }

    /// `Chance`: a random result `value` in `0..bound` for `purpose`, from `source` (CR 705, 706).
    pub const fn chance(
        batch: u16,
        purpose: Purpose,
        bound: u32,
        value: u32,
        source: SourceFlag,
    ) -> Self {
        Self::new(EventKind::Chance, batch)
            .with_cause(purpose as u8)
            .with_a(bound)
            .with_b(value)
            .with_flags(source as u8)
    }

    /// `Shuffle` of `seat`'s library; `c` is the payload offset of the staged order (CR 701.24a).
    pub const fn shuffle(batch: u16, seat: u8, order_at: u32, source: SourceFlag) -> Self {
        Self::new(EventKind::Shuffle, batch)
            .with_seat(seat)
            .with_c(order_at)
            .with_flags(source as u8)
    }

    /// The row as 16 little-endian bytes, the form journals and hashes read.
    pub const fn to_bytes(&self) -> [u8; 16] {
        let a = self.a.to_le_bytes();
        let b = self.b.to_le_bytes();
        let bt = self.batch.to_le_bytes();
        [
            self.kind,
            self.cause,
            bt[0],
            bt[1],
            a[0],
            a[1],
            a[2],
            a[3],
            b[0],
            b[1],
            b[2],
            b[3],
            self.c[0],
            self.c[1],
            self.c[2],
            self.bits_seat,
        ]
    }

    /// The row from 16 little-endian bytes.
    pub const fn from_bytes(x: &[u8; 16]) -> Self {
        Self {
            kind: x[0],
            cause: x[1],
            batch: u16::from_le_bytes([x[2], x[3]]),
            a: u32::from_le_bytes([x[4], x[5], x[6], x[7]]),
            b: u32::from_le_bytes([x[8], x[9], x[10], x[11]]),
            c: [x[12], x[13], x[14]],
            bits_seat: x[15],
        }
    }
}
