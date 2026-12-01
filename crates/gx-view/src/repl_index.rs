//! `gx-view::repl_index`: kind-mask buckets for replacement effects.
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) ("Data",
//! "Incremental behaviour"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The view lives in `derived` (D1) as fixed parts (07 "Data"): E entries of
//! 16 bytes (`ReplEntry`, generated from `07-repl-entry.toml`), an E-bit
//! `live` set, one E-bit set per bucket id (03 "Bucket keys",
//! `gx_state::event::bucket`), the u128 kind mask (D24), the u16 zone-move
//! class mask, `by_object` per slot and `next` per entry. E is S/4.
//!
//! Sources: every slot whose definition carries replacement entries (a
//! visible battlefield card, or a commander outside the command zone, which
//! carries the 903.9b rules entry), and every used shield row of the store
//! (CR 615.7). A source's abilities are read through [`stub`], a table of
//! hand-built definitions keyed by the reserved card ids from [`stub::FIRST`]
//! up. It is still the only source of slot entries: [`stub::defs`] returns
//! none for any other card id, so a real card lists no entry here. Only the
//! `chars` layer-6 flag (abilities lost) and the slot's zone, phasing and
//! face-down status are read besides.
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
//! index with no room left is [`DeriveError::Capacity`], never a dropped entry (07 "Failure
//! modes").

use crate::derive::{self, Buffer, DeriveError, Program, Pull, Source, ViewId, Work};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{EventKind, bucket};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone::ZoneClass;

mod build;
pub use build::may_hear;
pub(crate) use build::refresh;

mod bits;
pub mod commander;
pub use bits::{count, first, from_bytes, has, insert, is_empty, remove, to_bytes};
pub use commander::{COMMANDER_ZQ, commander_def, commander_here};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::ReplIndex;

/// Slot facets an entry's presence reads (07 "Read-sets and write-sets").
/// `FACE_DOWN` stands in for the abilities `chars` will supply (CR 708.2a).
/// `DESIGNATION` carries the commander marker the 903.9b entries read.
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::DESIGNATION;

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

/// CR 616.1 replacement classes, the entry's 3-bit `class` (07 "Decisions").
pub mod class {
    /// "Can't" effects: they win over every replacement (CR 614.17c).
    pub const CANT: u8 = 0;
    /// Control of an entering object (CR 616.1b).
    pub const CONTROL: u8 = 1;
    /// Copy effects on an entering object (CR 616.1c).
    pub const COPY: u8 = 2;
    /// Back face up on entering (CR 616.1d).
    pub const BACK_FACE: u8 = 3;
    /// Every other replacement and prevention effect (CR 616.1e).
    pub const OTHER: u8 = 4;
}

/// The entry's 5-bit `flags` (07-repl-entry.toml).
pub mod flags {
    /// The affected player or controller may decline it.
    pub const OPTIONAL: u8 = 1;
    /// A prevention effect (CR 615).
    pub const PREVENTION: u8 = 2;
    /// Ends after one use (CR 615.8).
    pub const ONCE: u8 = 4;
    /// Sourced by the rules, not an object.
    pub const RULES: u8 = 8;
    /// An ETB replacement of the entering object itself (CR 614.12).
    pub const ETB: u8 = 16;
}

/// Entry routines: until gx-prog carries replacement routines, `routine` is a
/// built-in rewrite, `form << 12 | arg`; gx-core `replace` interprets it.
pub mod routine {
    /// No rewrite (an entry with no routine never applies).
    pub const NONE: u8 = 0;
    /// Drop the event: a skip or a "can't" (CR 614.10, 614.17).
    pub const DROP: u8 = 1;
    /// Prevent `arg` of the amount, `0xFFF` = all (CR 615.1).
    pub const PREVENT: u8 = 2;
    /// Multiply the amount by `arg` (modified event, CR 614.1a).
    pub const MULTIPLY: u8 = 3;
    /// Add `arg` to the amount (modified event).
    pub const ADD: u8 = 4;
    /// Send a `ZoneMove` to zone code `arg` instead (gx-core `exec::zone_code`; CR 614.1a).
    pub const REDIRECT: u8 = 5;
    /// Instead, `arg` copies of the event (CR 614.1a, "instead" form).
    pub const REPEAT: u8 = 6;
    /// Instead, the affected seat gains `arg` life ("instead" form).
    pub const GAIN_INSTEAD: u8 = 7;
    /// A shield row's use: prevent up to the row's remaining amount and
    /// stage a `ShieldUse` with the amount used (CR 615.7; 07 "Shields").
    pub const SHIELD: u8 = 8;
    /// "All" for [`PREVENT`].
    pub const ALL: u16 = 0xFFF;

    /// The routine id of `form` with `arg` (12 bits).
    pub const fn code(form: u8, arg: u16) -> u16 {
        (form as u16) << 12 | (arg & 0xFFF)
    }
    /// The form of a routine id.
    pub const fn form(id: u16) -> u8 {
        (id >> 12) as u8
    }
    /// The argument of a routine id.
    pub const fn arg(id: u16) -> u16 {
        id & 0xFFF
    }
}

/// Affected and source filters: until `gx-prog::filter` reads `chars`, a
/// filter id is one of these relations to the entry's source.
pub mod filter {
    /// Anything.
    pub const ANY: u16 = 0;
    /// The source object itself.
    pub const SELF: u16 = 1;
    /// The source's controller, or an object that player controls.
    pub const YOU: u16 = 2;
    /// A player other than the source's controller, or their object.
    pub const OPPONENT: u16 = 3;
}

/// Qualifier rows (07 "Algorithms": `qual_test`): an entry's `qualifier`
/// byte is 0 for "any" or `k` for row `k - 1`, a cause mask and from-zone
/// and to-zone masks (one bit per [`zone::ZoneKind`]).
pub mod qual {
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
    /// No qualifier: every event of the bucket.
    pub const ANY: u8 = 0;
    /// "Would be destroyed" (CR 701.8): cause `Destroy`, any zones.
    pub const DESTROYED: u8 = 1;
    /// Cause `Create` only: a token creation (CR 111.1).
    pub const CREATED: u8 = 2;
    /// Every cause but `Create`.
    pub const NOT_CREATED: u8 = 3;

    const CREATE: u32 = 1 << Cause::Create as u32;
    /// Each row's causes; every row takes any from-zone and to-zone.
    const CAUSES: [u32; 3] = [1 << Cause::Destroy as u32, CREATE, ALL & !CREATE];

    /// Row `q`, or `None` for [`ANY`] and an id with no row.
    pub fn row(q: u8) -> Option<Row> {
        let causes = *CAUSES.get(usize::from(q.checked_sub(1)?))?;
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

/// Hand-built definitions keyed by card id: the stand-in for a source's
/// abilities until `chars` and the program carry them (the layer agent).
/// Card ids from [`stub::FIRST`] up are reserved for these.
pub mod stub {
    use super::{ReplDef, class, filter, flags, qual, routine};
    use gx_state::event::EventKind as K;
    use gx_state::zone::ZoneClass;

    /// The first reserved stub card id.
    pub const FIRST: u16 = 0xFF00;
    /// "If you would draw a card, draw two instead."
    pub const DRAW_TWO: u16 = 0xFF00;
    /// "If you would draw a card, gain 1 life instead."
    pub const DRAW_TO_LIFE: u16 = 0xFF01;
    /// "If a creature would die, exile it instead."
    pub const DIE_TO_EXILE: u16 = 0xFF02;
    /// "Prevent all damage that would be dealt to this creature."
    pub const PREVENT_SELF: u16 = 0xFF03;
    /// "If counters would be put on a permanent you control, twice that many."
    pub const DOUBLE_COUNTERS: u16 = 0xFF04;
    /// "Your opponents can't gain life."
    pub const OPPONENTS_CANT_GAIN: u16 = 0xFF05;
    /// "If you would gain life, gain that much plus 1."
    pub const GAIN_PLUS_ONE: u16 = 0xFF06;
    /// "Skip your untap step" (a `StepBegin` skip, CR 614.10).
    pub const SKIP_STEP: u16 = 0xFF07;
    /// "If you would draw a card, you may draw two instead" (optional).
    pub const MAY_DRAW_TWO: u16 = 0xFF08;
    /// "Prevent all damage sources your opponents control would deal to
    /// creatures you control" (a source filter, CR 615.1).
    pub const PREVENT_FROM_OPPONENTS: u16 = 0xFF09;
    /// "If a creature would be destroyed, exile it instead" (a qualifier
    /// row: cause `Destroy`).
    pub const DESTROY_TO_EXILE: u16 = 0xFF0A;
    /// "If a source would deal damage to this permanent, it deals double
    /// that damage instead" and "prevent 1 of any damage that would be dealt
    /// to this permanent": two damage entries on one recipient, so its
    /// controller orders them (CR 616.1e, 615).
    pub const DOUBLE_PREVENT_ONE: u16 = 0xFF0B;
    /// "If this permanent would be destroyed, exile it instead" (affected
    /// SELF, qualifier cause `Destroy`; CR 614.1a).
    pub const DESTROY_SELF_TO_EXILE: u16 = 0xFF0C;
    /// "Skip each of your steps; gain 1 life instead" (an instead routine on
    /// `StepBegin`, CR 614.10b: the step does not happen).
    pub const SKIP_STEP_GAIN: u16 = 0xFF0D;
    /// "If damage would be removed from a permanent you control, you may
    /// leave it marked instead" (an optional drop on `ClearDamage`: the
    /// cleanup batch that holds it waits on a choice, CR 616.1, 514.2).
    pub const MAY_KEEP_DAMAGE: u16 = 0xFF0E;
    /// "If a permanent would enter the battlefield, you may have it enter the
    /// battlefield instead" (optional; a batch holding an entering object
    /// waits on it, CR 614.1a, 616.1). It redirects the move to the
    /// battlefield's top: applied or declined, the object enters (a token
    /// creation keeps its move as staged).
    pub const MAY_ENTER: u16 = 0xFF0F;
    /// "If a permanent would enter the battlefield, you may exile it
    /// instead" (optional, CR 614.1a, 616.1): an entering card or spell goes
    /// to exile (an Aura's `Attach` is then dropped, CR 303.4f); a token
    /// creation is dropped, so no token is made (it would cease to exist in
    /// exile, CR 704.5d). Test card set and scenarios.
    pub const MAY_EXILE_ENTERING: u16 = 0xFF12;
    /// "Players can't lose the game" (a `SeatLeaves` drop, CR 104.3, 704.3;
    /// test card set only).
    pub const NOBODY_LOSES: u16 = 0xFF10;
    /// "If this permanent would be destroyed, it isn't" (a `ZoneMove` drop
    /// with qualifier cause `Destroy`, affected SELF; test card set only).
    pub const NOT_DESTROYED: u16 = 0xFF11;
    /// "Your opponents can't lose life" (a `LoseLife` drop, CR 119.8; test
    /// card set only).
    pub const OPPONENTS_CANT_LOSE: u16 = 0xFF13;

    /// "If a creature would die, return it to its owner's hand instead"
    /// (test card set only).
    pub const DIE_TO_HAND: u16 = 0xFF13;

    const fn def(kind: K, routine: u16, affected: u16) -> ReplDef {
        ReplDef {
            kind,
            zq: 0,
            qualifier: 0,
            class: class::OTHER,
            flags: 0,
            routine,
            affected,
            source: filter::ANY,
        }
    }

    const DRAW_TWO_DEFS: [ReplDef; 1] =
        [def(K::Draw, routine::code(routine::REPEAT, 2), filter::YOU)];
    const DRAW_TO_LIFE_DEFS: [ReplDef; 1] = [def(
        K::Draw,
        routine::code(routine::GAIN_INSTEAD, 1),
        filter::YOU,
    )];
    const DIE_TO_EXILE_DEFS: [ReplDef; 1] = [ReplDef {
        zq: 1 << ZoneClass::Die as u16,
        ..def(
            K::ZoneMove,
            routine::code(routine::REDIRECT, 5),
            filter::ANY,
        )
    }];
    const DIE_TO_HAND_DEFS: [ReplDef; 1] = [ReplDef {
        routine: routine::code(routine::REDIRECT, 1),
        ..DIE_TO_EXILE_DEFS[0]
    }];
    const PREVENT_SELF_DEFS: [ReplDef; 1] = [ReplDef {
        flags: flags::PREVENTION,
        ..def(
            super::DAMAGE_KIND,
            routine::code(routine::PREVENT, routine::ALL),
            filter::SELF,
        )
    }];
    const DOUBLE_COUNTERS_DEFS: [ReplDef; 1] = [def(
        K::AddCounters,
        routine::code(routine::MULTIPLY, 2),
        filter::YOU,
    )];
    const OPPONENTS_CANT_GAIN_DEFS: [ReplDef; 1] = [ReplDef {
        class: class::CANT,
        ..def(
            K::GainLife,
            routine::code(routine::DROP, 0),
            filter::OPPONENT,
        )
    }];
    const OPPONENTS_CANT_LOSE_DEFS: [ReplDef; 1] = [ReplDef {
        class: class::CANT,
        ..def(
            K::LoseLife,
            routine::code(routine::DROP, 0),
            filter::OPPONENT,
        )
    }];
    const GAIN_PLUS_ONE_DEFS: [ReplDef; 1] = [def(
        K::GainLife,
        routine::code(routine::ADD, 1),
        filter::YOU,
    )];
    const SKIP_STEP_DEFS: [ReplDef; 1] = [def(
        K::StepBegin,
        routine::code(routine::DROP, 0),
        filter::YOU,
    )];
    const SKIP_STEP_GAIN_DEFS: [ReplDef; 1] = [def(
        K::StepBegin,
        routine::code(routine::GAIN_INSTEAD, 1),
        filter::YOU,
    )];

    const MAY_KEEP_DAMAGE_DEFS: [ReplDef; 1] = [ReplDef {
        flags: flags::OPTIONAL,
        ..def(K::ClearDamage, routine::code(routine::DROP, 0), filter::YOU)
    }];

    const MAY_ENTER_DEFS: [ReplDef; 1] = [ReplDef {
        zq: 1 << ZoneClass::Enter as u16,
        flags: flags::OPTIONAL,
        // Exec zone code 2: the battlefield.
        ..def(
            K::ZoneMove,
            routine::code(routine::REDIRECT, 2),
            filter::ANY,
        )
    }];

    const MAY_EXILE_ENTERING_DEFS: [ReplDef; 2] = [
        ReplDef {
            qualifier: qual::NOT_CREATED,
            routine: routine::code(routine::REDIRECT, 5),
            ..MAY_ENTER_DEFS[0]
        },
        ReplDef {
            qualifier: qual::CREATED,
            routine: routine::code(routine::DROP, 0),
            ..MAY_ENTER_DEFS[0]
        },
    ];

    const NOBODY_LOSES_DEFS: [ReplDef; 1] = [ReplDef {
        class: class::CANT,
        ..def(K::SeatLeaves, routine::code(routine::DROP, 0), filter::ANY)
    }];

    const MAY_DRAW_TWO_DEFS: [ReplDef; 1] = [ReplDef {
        flags: flags::OPTIONAL,
        ..DRAW_TWO_DEFS[0]
    }];
    const PREVENT_FROM_OPPONENTS_DEFS: [ReplDef; 1] = [ReplDef {
        flags: flags::PREVENTION,
        source: filter::OPPONENT,
        ..def(
            super::DAMAGE_KIND,
            routine::code(routine::PREVENT, routine::ALL),
            filter::YOU,
        )
    }];
    const DESTROY_TO_EXILE_DEFS: [ReplDef; 1] = [ReplDef {
        qualifier: qual::DESTROYED,
        ..DIE_TO_EXILE_DEFS[0]
    }];

    const DESTROY_SELF_TO_EXILE_DEFS: [ReplDef; 1] = [ReplDef {
        affected: filter::SELF,
        ..DESTROY_TO_EXILE_DEFS[0]
    }];
    const NOT_DESTROYED_DEFS: [ReplDef; 1] = [ReplDef {
        class: class::CANT,
        routine: routine::code(routine::DROP, 0),
        ..DESTROY_SELF_TO_EXILE_DEFS[0]
    }];

    const DOUBLE_PREVENT_ONE_DEFS: [ReplDef; 2] = [
        def(
            super::DAMAGE_KIND,
            routine::code(routine::MULTIPLY, 2),
            filter::SELF,
        ),
        ReplDef {
            flags: flags::PREVENTION,
            ..def(
                super::DAMAGE_KIND,
                routine::code(routine::PREVENT, 1),
                filter::SELF,
            )
        },
    ];

    /// The stub card a scenario names (`"Stub Draw Two"` and so on), if any.
    pub fn by_name(name: &str) -> Option<u16> {
        Some(match name {
            "Stub Draw Two" => DRAW_TWO,
            "Stub Draw To Life" => DRAW_TO_LIFE,
            "Stub Die To Exile" => DIE_TO_EXILE,
            "Stub Prevent Self" => PREVENT_SELF,
            "Stub Double Counters" => DOUBLE_COUNTERS,
            "Stub Opponents Cant Gain" => OPPONENTS_CANT_GAIN,
            "Stub Opponents Cant Lose" => OPPONENTS_CANT_LOSE,
            "Stub Gain Plus One" => GAIN_PLUS_ONE,
            "Stub Skip Step" => SKIP_STEP,
            "Stub May Draw Two" => MAY_DRAW_TWO,
            "Stub Prevent From Opponents" => PREVENT_FROM_OPPONENTS,
            "Stub Destroy To Exile" => DESTROY_TO_EXILE,
            "Stub Double Prevent One" => DOUBLE_PREVENT_ONE,
            "Stub Destroy Self To Exile" => DESTROY_SELF_TO_EXILE,
            "Stub Skip Step Gain" => SKIP_STEP_GAIN,
            "Stub May Keep Damage" => MAY_KEEP_DAMAGE,
            "Stub May Enter" => MAY_ENTER,
            "Stub May Exile Entering" => MAY_EXILE_ENTERING,
            "Stub Die To Hand" => DIE_TO_HAND,
            // Triggered-ability stubs (08) share the scenario name table.
            _ => return crate::trig_index::stub::by_name(name),
        })
    }

    /// The replacement definitions of card `card` (none for a real card yet).
    pub fn defs(card: u16) -> &'static [ReplDef] {
        match card {
            DRAW_TWO => &DRAW_TWO_DEFS,
            DRAW_TO_LIFE => &DRAW_TO_LIFE_DEFS,
            DIE_TO_EXILE => &DIE_TO_EXILE_DEFS,
            PREVENT_SELF => &PREVENT_SELF_DEFS,
            DOUBLE_COUNTERS => &DOUBLE_COUNTERS_DEFS,
            OPPONENTS_CANT_GAIN => &OPPONENTS_CANT_GAIN_DEFS,
            OPPONENTS_CANT_LOSE => &OPPONENTS_CANT_LOSE_DEFS,
            GAIN_PLUS_ONE => &GAIN_PLUS_ONE_DEFS,
            SKIP_STEP => &SKIP_STEP_DEFS,
            MAY_DRAW_TWO => &MAY_DRAW_TWO_DEFS,
            PREVENT_FROM_OPPONENTS => &PREVENT_FROM_OPPONENTS_DEFS,
            DESTROY_TO_EXILE => &DESTROY_TO_EXILE_DEFS,
            DOUBLE_PREVENT_ONE => &DOUBLE_PREVENT_ONE_DEFS,
            DESTROY_SELF_TO_EXILE => &DESTROY_SELF_TO_EXILE_DEFS,
            SKIP_STEP_GAIN => &SKIP_STEP_GAIN_DEFS,
            MAY_KEEP_DAMAGE => &MAY_KEEP_DAMAGE_DEFS,
            MAY_ENTER => &MAY_ENTER_DEFS,
            NOBODY_LOSES => &NOBODY_LOSES_DEFS,
            NOT_DESTROYED => &NOT_DESTROYED_DEFS,
            MAY_EXILE_ENTERING => &MAY_EXILE_ENTERING_DEFS,
            DIE_TO_HAND => &DIE_TO_HAND_DEFS,
            _ => &[],
        }
    }
}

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
        if len == gx_state::store::index_bytes(e, s) && e <= MAX_E && e.is_multiple_of(8) {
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
    const fn by_object(&self) -> usize {
        self.zq() + 2
    }
    const fn next(&self) -> usize {
        self.by_object() + 2 * self.s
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

fn entry_from(b: &[u8]) -> ReplEntry {
    let w = |i: usize| b.get(i).copied().unwrap_or(0);
    let h = |i: usize| u16::from_le_bytes([w(i), w(i + 1)]);
    ReplEntry {
        source: u32::from_le_bytes([w(0), w(1), w(2), w(3)]),
        routine: h(4),
        affected_filter: h(6),
        source_filter: h(8),
        kind: w(10),
        qualifier: w(11),
        bits_class: w(12),
        reserve: w(13),
        shield: h(14),
    }
}

fn entry_bytes(e: &ReplEntry) -> [u8; 16] {
    let mut o = [0u8; 16];
    o[0..4].copy_from_slice(&e.source.to_le_bytes());
    o[4..6].copy_from_slice(&e.routine.to_le_bytes());
    o[6..8].copy_from_slice(&e.affected_filter.to_le_bytes());
    o[8..10].copy_from_slice(&e.source_filter.to_le_bytes());
    o[10] = e.kind;
    o[11] = e.qualifier;
    o[12] = e.bits_class;
    o[13] = e.reserve;
    o[14..16].copy_from_slice(&e.shield.to_le_bytes());
    o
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
    let v = d.view();
    let lay = Layout::of(v.repl_index.len(), v.s).ok_or(DeriveError::Mismatch)?;
    Ok(ReplIndex {
        buf: v.repl_index,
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

/// The builder of one rebuild: writes entries into the region.
struct Build<'b> {
    buf: &'b mut [u8],
    lay: Layout,
    n: usize,
    kinds: u128,
    zq: u16,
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
        kind: def.kind as u8,
        qualifier: def.qualifier,
        bits_class: 0,
        reserve: 0,
        shield,
    };
    e.set_class(def.class);
    e.set_flags(def.flags);
    e
}

/// The event kind prevention shields and damage replacements listen on: the
/// damage itself, `DamageDealt`, probed before its results are staged (CR
/// 120.4b, 615; 07 "Damage").
pub const DAMAGE_KIND: EventKind = EventKind::DamageDealt;

/// The shield entry of a row: prevention of damage to its recipient, an
/// object or a seat (CR 615.7); [`routine::SHIELD`] prevents up to the row's
/// remaining amount.
fn shield_def() -> ReplDef {
    ReplDef {
        kind: DAMAGE_KIND,
        zq: 0,
        qualifier: 0,
        class: class::OTHER,
        flags: flags::PREVENTION | flags::RULES,
        routine: routine::code(routine::SHIELD, 0),
        affected: filter::SELF,
        source: filter::ANY,
    }
}
