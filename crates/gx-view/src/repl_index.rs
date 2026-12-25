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
pub(crate) use build::refresh;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use build::{form_counts, reset_form_counts};
pub use build::{may_hear, shield_prevents};

mod bits;
mod cant;
mod codec;
use codec::{entry_bytes, entry_from, put_u16, u16_at};
pub mod chance;
pub mod commander;
mod counters;
mod defs;
pub mod drawn;
pub mod energy;
pub mod everywhere;
pub mod less;
pub mod permanent;
pub mod program;
pub mod put_counters;
pub mod rebound;
pub mod reflex;
mod same;
pub mod skip_step;
pub mod unearth;
pub mod yard_grant;
pub use bits::{count, first, from_bytes, has, insert, is_empty, remove, to_bytes};
pub use commander::{COMMANDER_ZQ, commander_def, commander_here};
pub use commander::{commander_draw_def, commander_drawable};
pub use counters::defs_of as counter_defs;
pub use counters::{finality_def, shield_damage_def, shield_destroy_def};
pub use defs::defs;
pub use unearth::{unearth_def, unearth_here};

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
    /// A regeneration shield row's use: replace destruction (`ZoneMove`
    /// cause `Destroy`) with `Tap`, `ClearDamage`, `RemoveFromCombat` (when
    /// attacking or blocking) and `ShieldUse` (CR 614.8, 701.19; 07 "Shields").
    pub const REGENERATE: u8 = 9;
    /// Send a battlefield-to-graveyard `ZoneMove` to exile instead, and stage
    /// the creation of the token `Program::repl_token(source card, arg)` under
    /// the source's controller, as part of the same modified event
    /// (CR 614.1a, 614.6, 111.1). `arg` is the source card's rider index.
    pub const EXILE_RIDER: u8 = 10;
    /// Remove one counter of kind `arg` from the affected object instead of the
    /// event: the rules entry of a counter that replaces what would happen to
    /// its permanent (CR 122.1c shield: damage and destruction).
    pub const COUNTER_INSTEAD: u8 = 11;
    /// The zone-replacement lane's rewrites, by `arg` (gx-core `replace::zone_redirect`;
    /// CR 614.1a, 614.1c, 401.3, 701.24): the move to the owner's library with
    /// the library shuffled after it (`0`; `1`: the object revealed first), or
    /// the entering object tapped (`2`).
    pub const ZONE_REPL: u8 = 12;
    /// A discard of a card with madness (CR 702.35a): the move goes to exile
    /// instead, and gx-core `replace` marks the exiled card so its madness
    /// trigger pends (`trigger::madness`). `arg` is unused.
    pub const MADNESS: u8 = 13;
    /// A [`SHIELD`] whose prevention carries a rider (CR 615.5): right after the
    /// use, the shield's controller gains life equal to the amount it prevented
    /// (`arg` unused). gx-core `replace::rider` stages the gain.
    pub const SHIELD_GAIN: u8 = 14;
    /// Umbra armor (CR 702.89a, 614.1a): replace destruction (`ZoneMove` cause
    /// `Destroy`) of the enchanted permanent with `ClearDamage` on it and
    /// `ZoneMove` (`Cause::Destroy`) on the source Aura (`arg` 0); `arg` 1 and 2
    /// are damage redirects (`repl_index::permanent`, CR 614.9).
    pub const UMBRA_ARMOR: u8 = 15;
    /// "All" for [`PREVENT`].
    pub const ALL: u16 = 0xFFF;
    pub use super::everywhere::DREDGE;
    /// The bits of a [`REPEAT`] argument that make it a token rider: no copy
    /// count reaches them (a `u8`). The rest of the argument is the source
    /// card's rider index, as for [`EXILE_RIDER`].
    pub const TOKEN_MASK: u16 = 0xC00;
    /// A [`REPEAT`] argument that adds the token `Program::repl_token(source
    /// card, index)` to a creation row ("plus an additional token", CR 614.1a).
    pub const TOKEN_PLUS: u16 = 0x800;
    /// A [`REPEAT`] argument that makes a creation row that token instead ("that
    /// many ... instead", CR 614.1a).
    pub const TOKEN_SWAP: u16 = 0xC00;
    /// With [`TOKEN_PLUS`]: the rider adds one token for each creation row the
    /// entry meets in the batch (`that many`, CR 614.1a), not one. The rider
    /// index is the bits below it.
    pub const TOKEN_THAT_MANY: u16 = 0x200;
    /// The bits of a token rider's argument that are the rider index.
    pub const TOKEN_INDEX: u16 = 0x1FF;
    /// [`TOKEN_SWAP`] with [`TOKEN_THAT_MANY`]: "instead create one of each" of several faces,
    /// one replacement effect (CR 614.1a, 614.5). The row becomes the first face, and one token
    /// of every other face is added to it. The low six bits are the rider index of the first
    /// face, the three above them how many faces follow it.
    pub const TOKEN_EACH: u16 = TOKEN_SWAP | TOKEN_THAT_MANY;
    /// The bits of a [`TOKEN_EACH`] argument above the first face's rider index.
    pub const EACH_MORE: u16 = 6;
    /// The rider index of the first face of routine id `id` and how many follow it, when it is
    /// a [`TOKEN_EACH`] rider.
    pub const fn each_faces(id: u16) -> Option<(u16, u16)> {
        let (at, low) = (arg(id) & TOKEN_INDEX, (1 << EACH_MORE) - 1);
        if is_token_rider(id) && arg(id) & TOKEN_EACH == TOKEN_EACH {
            Some((at & low, at >> EACH_MORE))
        } else {
            None
        }
    }
    /// Whether routine id `id` is a [`REPEAT`] token rider.
    pub const fn is_token_rider(id: u16) -> bool {
        form(id) == REPEAT && arg(id) & 0x800 != 0
    }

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
    /// The source's controller, the player alone (CR 615.1, 120.3); only an
    /// entering permanent's own counters read it as an object that player
    /// controls (CR 614.1c). See [`YOUR_OBJECT`].
    pub const YOU: u16 = 2;
    /// A player other than the source's controller, or their object.
    pub const OPPONENT: u16 = 3;
    /// A nontoken creature a player other than the source's controller
    /// controls (CR 111.1, 205.2, 109.4).
    pub const OPPONENT_NONTOKEN_CREATURE: u16 = 4;
    /// A creature that has none of the subtype the entry's routine names in
    /// its 12-bit argument (CR 205.3, 615.2), the source clause of a created
    /// prevention: "damage from non-Spider creatures". The `SHIELD` routine
    /// reads no argument of its own, and a subtype id is never 0, so the
    /// argument carries the id; `gx-compile::replace` refuses an id past the
    /// 12 bits it holds.
    pub const NON_SUBTYPE_CREATURE: u16 = 5;
    /// A creature on the battlefield the source's controller controls, as a
    /// damage source (CR 614.1a, 110.4): "a creature you control deals double
    /// damage" (M1P-8a, `gx-core::replace::damage_amount`).
    pub const CREATURE_YOU: u16 = 6;
    /// A creature on the battlefield the source's controller controls other
    /// than the source itself, as the affected object (CR 615.1a): "other
    /// creatures you control" (M1P-8a, `gx-core::replace::damage_amount`).
    pub const OTHER_CREATURE_YOU: u16 = 7;
    /// A creature, as a damage source, in whatever zone it is: a static
    /// prevention keyed to a source's properties reads sources off the
    /// battlefield too (CR 609.7c; `gx-core::replace::source::creature`).
    pub const CREATURE: u16 = 8;
    // M1P-8b: 10 to 13 are the zone-replacement lane's (`gx-core::replace::zone_redirect`).
    /// A creature entering under a player other than the source's controller,
    /// read as it would exist on the battlefield (CR 614.1c, 614.12).
    pub const ENTERING_OPPONENT_CREATURE: u16 = 10;
    /// An instant or sorcery card that is not a token, in any zone (CR 108.2).
    pub const SPELL_CARD: u16 = 11;
    /// The source itself in whatever zone it is (CR 113.6). An entry with this
    /// affected filter is listed while its source is in any zone ([`super::everywhere`]).
    pub const SELF_ANYWHERE: u16 = 12;
    // Rules chunk r13: source clauses and host for fixed-amount prevention (CR 615.10).
    /// White damage source, in any zone (CR 105.2, 609.7c); U/B/R/G follow in WUBRG order.
    pub const COLOUR_W: u16 = 14;
    /// A blue damage source.
    pub const COLOUR_U: u16 = 15;
    /// A black damage source.
    pub const COLOUR_B: u16 = 16;
    /// A red damage source.
    pub const COLOUR_R: u16 = 17;
    /// A green damage source.
    pub const COLOUR_G: u16 = 18;
    /// An artifact damage source, in any zone (CR 609.7c).
    pub const ARTIFACT: u16 = 19;
    /// Object the source is attached to (CR 301.5, 303.4): equipped/enchanted creature.
    pub const HOST: u16 = 20;
    /// A creature an opponent controls, token or not (CR 614.1a, 700.4).
    pub const OPPONENT_CREATURE: u16 = 21;
    /// An object the source's controller controls, never the player (CR 615.1, 109.4).
    pub const YOUR_OBJECT: u16 = 22;
    /// A nontoken creature card owned by an opponent (CR 614.1a, 614.6).
    pub const OPPONENT_OWNED_NONTOKEN_CREATURE: u16 = 23;
    /// Chosen damage source in `Shield::source`, fixed recipient (CR 615.6).
    pub const SHIELD_SOURCE: u16 = 24;
    /// Chosen damage source in `Shield::source`, any recipient (CR 615.6).
    pub const SHIELD_SOURCE_ANY: u16 = 25;
    /// A red instant or sorcery spell you control (CR 112.1, 105.2, 614.1a).
    pub const RED_SPELL_YOU: u16 = 26;
    /// A red planeswalker permanent you control (CR 306.1, 105.2, 614.1a).
    pub const RED_PLANESWALKER_YOU: u16 = 27;
    /// Source's owner drawing while the source is in a graveyard (CR 702.52a).
    pub const GRAVEYARD_OWNER: u16 = 28;
    pub use super::commander::DRAWN_SELF;
    pub use super::yard_grant::GRANT_GRAVEYARD_LAND;

    /// The code of a plain shield row's source filter `f`, without the source
    /// properties a chosen-source row keeps above it (CR 615.9;
    /// `gx_prog::op::SHIELD_PROPS_SHIFT`). A program code is left whole.
    pub const fn shield_code(f: u16) -> u16 {
        if f & 0x8000 == 0 { f & 0xFF } else { f }
    }

    /// The WUBRG bit a colour source filter names, if `f` is one.
    pub const fn colour_bit(f: u16) -> Option<u8> {
        if f >= COLOUR_W && f <= COLOUR_G {
            Some(1 << (f - COLOUR_W))
        } else {
            None
        }
    }
}

/// Qualifier rows (07 "Algorithms": `qual_test`): an entry's `qualifier`
/// byte is 0 for "any" or `k` for row `k - 1`, a cause mask and from-zone
/// and to-zone masks (one bit per [`zone::ZoneKind`]), or a kind's own row
/// ([`COMBAT`], [`WON`]).
pub mod qual {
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
    /// No qualifier: every event of the bucket.
    pub const ANY: u8 = 0;
    /// "Would be destroyed" (CR 701.8): cause `Destroy`, any zones.
    pub const DESTROYED: u8 = 1;
    /// Cause `Create` only: a token creation (CR 111.1).
    pub const CREATED: u8 = 2;
    /// Every cause but `Create`.
    pub const NOT_CREATED: u8 = 3;
    /// `SeatLeaves` with cause `LOSE` only: "can't lose the game" does not stop
    /// a concession (CR 104.3a, 104.3b).
    pub const LOST: u8 = 4;
    /// Combat damage only (CR 510.2, 120.4): a `DamageDealt` row whose
    /// `flags` bit 0 is set. It tests the row's own flag rather than a cause
    /// or a zone pair, so [`row`] has no cause row for it ([`test`] never
    /// passes a zone move) and `gx-core::replace` reads the flag.
    pub const COMBAT: u8 = 5;
    /// "Would win the game" (CR 104.2b, 101.2): a `GameOver` row. It tests
    /// the event's winner seat mask against the entry's affected filter, so
    /// [`row`] has no cause row for it ([`test`] never passes a zone move)
    /// and `gx-core::replace` reads the event.
    pub const WON: u8 = 6;
    /// Noncombat damage only (CR 120.2): a `DamageDealt` row whose combat
    /// flag is clear (M1P-8a, `gx-core::replace::damage_amount`). Like
    /// [`COMBAT`] it has no cause row.
    pub const NONCOMBAT: u8 = 7;
    /// Cause `Discard` only, any zones: "if a player would discard this card"
    /// (CR 701.9a, 702.35a).
    pub const DISCARDED: u8 = 8;
    /// Base qualifier id for a `StepBegin` step skip (CR 614.10):
    /// `STEP_BASE + step_id` (`0..=11`, matching `gx-core::control::step::id`).
    /// Like [`COMBAT`] and [`WON`], it has no cause row; `gx-core::replace::qual`
    /// tests `ev.c()` against the step id.
    pub const STEP_BASE: u8 = 16;
    /// Highest step qualifier id (`STEP_BASE + 11`, Cleanup).
    pub const STEP_LAST: u8 = STEP_BASE + 11;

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
            super::rebound::RESOLVED => 1 << Cause::Resolve as u32,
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
    /// `RemoveCounters`), falling back to `self.kinds()` for any other kind.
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
    let v = d.view();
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
                let own = build::piled_defs(prog, (copies, f.piles), s, v.chars, si);
                let vis = build::visible(prog, &f, v.chars, si, s) && skip_step::enabled(prog);
                let skips = vis
                    .then(|| skip_step::piled_defs(prog, (copies, f.piles), s, v.chars, si))
                    .into_iter()
                    .flatten();
                let g = yard_grant::def_for(&grants, v.chars, si, s);
                same::slot_step(own, skips, g, s, &idx, (n, i), src)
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
