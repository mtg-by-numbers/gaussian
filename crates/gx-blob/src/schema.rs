//! `gx-blob::schema`: the canonical state blob: schema.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The blob is the 32-byte [`BlobHeader`](d12_state_blob::BlobHeader) (12,
//! "Data") and then one section per store region, each framed by its tag,
//! its version and its length, and written as fixed-width little-endian
//! records (12, "Decisions": codec). Nothing here names a byte offset or a
//! region size:
//!
//! - every record's wire form is its fields in the generated layout's order
//!   (`docs/hld/layouts/*.toml` through `tools/gen/layouts.py`); a const
//!   assert per field proves the order and the widths equal the generated
//!   struct's, so the bytes are the spec's bytes;
//! - each region's length is its type's, so a slot count or a pool size the
//!   store changes reaches the blob with no edit here;
//! - a section's version is a fold of its record shape, and the schema
//!   version is a fold of every section plus [`HISTORY_REV`]; a field added to
//!   a layout spec changes them, and an old blob is refused.
//!
//! A record or a store region with no wire entry here fails to compile (each
//! entry destructures its type exhaustively), so a layout change can never be
//! dropped from the blob in silence.

use crate::codec::{CodecError, Reader, Writer};
use gx_state::journal::Mark;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Header, Lki, Seat, SeatFacts, Slot};
use gx_state::store::d04_control_stack::{Control, TurnPlan};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeRecord, LkiSpill, LkiSpillPool};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
use gx_state::store::d10_combat::{BlockPair, Combatant};
use gx_state::store::d11_copy_faces::{Patch, Pile};
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::ZoneHeader;

// State blob records from docs/hld/layouts/12-*.toml (tools/gen/layouts.py);
// generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));

use d12_state_blob::BlobHeader;

/// The blob header's magic (12-blob-header.toml, `magic`).
pub const MAGIC: [u8; 4] = *b"GXB1";
/// Bumped by hand for a new history fact (D17), which changes what a tally id
/// means without changing any record's shape, and for a mark's value that means
/// another thing (3: the permission to play a card is a row of the program; 4: a
/// name word holds two name ids, and a permanent keeps the excess damage of the turn;
/// 5: no mark on a card says that it may be cast this turn, and an entry's questions, the first tap
/// of a turn and who put counters on an object have marks; 6: no mark gives a suspended card's spell haste, a
/// waiting phase counts its equals, and a chosen card name and the seat an object enters under are links;
/// 7: a last-known row keeps an ability that left the stack and the blockers of an attacker, a delayed trigger
/// its source as it left, a pair of creatures and a chosen number are links, and a draw may wait for the
/// routine that runs in its place; 8: turn rules have a second page, crewing, saddling, the first card of a
/// melded permanent and "can't be countered" are links, an effect may last until the end of a later turn or a
/// step, a last-known row says how many faces its object had, and one mark waits for every price of entering;
/// 9: a phase, a turn and a delayed trigger carry a tag, an effect may last while its source stays tapped or until
/// a player's next combat phase ends, the history row keeps what was so in earlier turns, an ability's linked
/// card, a card type and odd or even are links, and a seat's copy numbers its face-down cards anew; 10: a card's
/// word says which alternative cost was paid and whether it was milled or discarded this turn, an effect may leave
/// keywords out, the seats in whose last turn a creature attacked are a link, and blockers may be declared by
/// another player; 11: a last-known row says whether its object was equipped, enchanted or modified, a rule for the
/// rest of the game is an effect and no mark, the counters and the tapped state a spell enters with are links, and a
/// check of state-based actions may stand after a text that took the place of one; 12: a turn counts its main phases,
/// the points a permanent was dealt this turn are links by seat, and a waiting mark says what enters blocks; 13: the
/// uses of an ability in a turn are counted in rows by the ability, one for each bit of the count; 14: a choice in a loop over the players names the
/// set with what the players before picked, and a set may collect what a batch deals damage to; 15: a set may collect
/// what a batch puts counters on, and a staged row that adds a patch may carry the whole patch while a replacement waits; 16: the
/// cost plan of an activation holds the kinds of counter its player said and the permanent they leave, a targets run
/// may hold a player past the eighth target, a card's word says that a spell was cast by its own card's permission,
/// and an exile of cards one by one may wait for its player's word before each; 17: the way
/// a choice of costs is paid is its number; 18: a choice names where the votes before it are held, a land play
/// says which permission it uses, and a permanent that has dealt damage has a link; 19: a
/// unit of restricted mana names a row of the program, a cast says that it is made with retrace, and an effect may last
/// until its player pays for its end; 20: a cast says which way of casting its card was given it uses, a token is
/// linked to the ability that created it, and an object's marks of the turn say that it was declared as a blocker; 21: a
/// spell keeps which kinds of source its mana came from, a cost row counts for the next spell of its player alone, the
/// question about a card drawn first names the permanent that asks, a creature that enters attacking may wait for the
/// player it attacks, an added phase that was used gives its place back, and
/// what holds in the next turn or combat phase of its object's controller asks who that is by then; 22: stickers on
/// objects have rows of their own and a player has tickets, a use of a permission to play is an act, and a permanent
/// says whose pool holds the mana it made; 23: ten kinds of counter are given to the names that the game's cards use,
/// the class of mana of a chosen creature type says what kinds of source it came from, a step that ends holds the
/// player asked what unspent mana becomes and the answer, a waiting shield may be about what its text names, keep a
/// last-known row as its source or name the chosen source in the place of its maker, and a last-known row may hold the
/// stickers of its object; 24: a permanent keeps the choice of an ability that a copy effect gave it, with the number
/// of that effect; 25: the copiable values of a merged permanent name the cards under its top by patches, so what copies
/// it has them, a waiting frame keeps the patches of its targets' images, a last-known row says how often its object had
/// mutated, a waiting miracle and its cast say that the card was given it, a delayed trigger may end with the combat
/// phase and may follow what damage is dealt to, a spell says that it was cast by its own permission as though it had
/// flash, and a delayed trigger may sacrifice what that spell became; 26: a spell may have counters that its permanent
/// enters with under a condition, link 0x7FC7, the facts of a cast say what was controlled as it was made beside its
/// one optional cost, a secret answer may be a player, kept as the bit of the seat, or a word, by its number from 1,
/// and its link says that it is a player, a question for new targets of a copy says how many seats lie between its
/// controller and that of its original, an ability on the stack keeps the object that gave it while its cost is paid,
/// the cards exiled to craft a permanent are linked to it, and a waiting move into exile says that its card goes on an
/// adventure; 27: a delayed trigger may bring a permanent that phased out back tapped, the row of an effect that adds to
/// damage keeps by how much, and the row of an effect on what a player or their permanents are dealt keeps that player;
/// 28: a creature keeps the players it was declared as an attacker against this turn, a permanent the ability that
/// triggered and triggers only once, a question about a given miracle the permanent that gives it, and the order said so
/// far of merged cards that go into a library is one number; 29: a creature keeps which creatures it blocked in each
/// combat phase of the turn, the last phase it attacked and blocked in and that it became blocked, a tally is kept of a
/// player's own last turn, an effect lasts for an added combat phase, and a move to a hand says that one card of each
/// permanent counts; 30: an attacker whose attacked permanent left combat has no target and says whether that was a
/// planeswalker, a card in a graveyard keeps the combat phase it was put there in, and the mark of what a creature
/// enlisted stays until the combat phase ends; 31: an effect lasts while the permanent it affects stays tapped, or
/// sleeps until an added turn begins and lasts through it, a delayed trigger says that it waits only while the card
/// that made it stays in exile, and a spell, like an ability, keeps the row of what its cost sacrificed, on the stack
/// and in the copy that is held of it once it left; 32: a permanent says that it is harnessed, and a waiting trigger
/// on cards milled takes in the cards of a later part of the same mill; 33: a delayed trigger lasts until the end of
/// its controller's next turn, and a choice of cards can ask for a card type of its own for each; 34: the copy held
/// of a permanent that left says how many objects were attached to it, and that choice can ask for permanent types
/// only).
pub const HISTORY_REV: u16 = 34;
/// The CR edition the engine follows, as yyyymmdd: `tools/spike/pins.toml`'s
/// `[cr] effective` (docs/README.md "Pins"). Decode refuses any other (F28).
pub const CR_EDITION: u32 = 20_261_106;
/// The tag of the store's sparse pending section.
pub(crate) const PENDING_TAG: u16 = 17;

/// Row count and free-mask byte width of the `pending` section for `seats`.
pub(crate) const fn pending_dims(seats: u8) -> (usize, usize) {
    let n = seats as usize;
    let rows = gx_state::store::pending_rows(n, n * gx_state::store::SLOTS_PER_SEAT);
    (rows, gx_state::store::mask_words(rows) * 4)
}
/// Header `level`: L0, no frames (D10).
pub const LEVEL_L0: u8 = 0;
/// Header `level`: L1, with the control stack (D10).
pub const LEVEL_L1: u8 = 1;

/// A section's frame: tag u16, version u16, length u32, little-endian.
pub mod frame {
    use core::mem::size_of;
    /// The tag's offset in the frame.
    pub const TAG: usize = 0;
    /// The version's offset in the frame.
    pub const VERSION: usize = TAG + size_of::<u16>();
    /// The payload length's offset in the frame.
    pub const LEN: usize = VERSION + size_of::<u16>();
    /// Bytes in a frame.
    pub const SIZE: usize = LEN + size_of::<u32>();
}

/// One section of the blob: a store region (01's ledger row) and its frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Section {
    /// Its tag: its position in the store's region order, from 1.
    pub tag: u16,
    /// Its version: a fold of its record shape.
    pub version: u16,
    /// Payload bytes, from the region's type.
    pub bytes: usize,
    /// The store field it carries.
    pub name: &'static str,
}

impl Section {
    /// A placeholder, never in a table.
    pub const NONE: Self = Self {
        tag: 0,
        version: 0,
        bytes: 0,
        name: "",
    };
}

const SEED: u64 = 0xcbf2_9ce4_8422_2325;
const ARRAY: u64 = 0x41;
const RECORD: u64 = 0x52;
const SPARSE: u64 = 0x53;

/// One step of the shape fold (64-bit FNV-1a over a word).
pub const fn mix(h: u64, x: u64) -> u64 {
    let mut h = h;
    let mut i = 0;
    while i < 8 {
        h ^= (x >> (8 * i)) & 0xff;
        h = h.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    h
}

/// A 64-bit shape folded to a 16-bit version.
pub const fn fold16(h: u64) -> u16 {
    (h ^ (h >> 16) ^ (h >> 32) ^ (h >> 48)) as u16
}

/// A value with a fixed little-endian wire form.
pub trait Wire {
    /// Bytes on the wire.
    const BYTES: usize;
    /// The shape: widths, signedness and record structure, not counts.
    const SHAPE: u64;
    /// Writes the value.
    fn put(&self, w: &mut Writer<'_>) -> Result<(), CodecError>;
    /// Reads the value in place.
    fn get(&mut self, r: &mut Reader<'_>) -> Result<(), CodecError>;
}

/// `T::BYTES` of a field, by reference (the record asserts take it from `ZERO`).
pub const fn bytes_of<T: Wire>(_: &T) -> usize {
    T::BYTES
}

/// `T::SHAPE` of a field, by reference.
pub const fn shape_of<T: Wire>(_: &T) -> u64 {
    T::SHAPE
}

macro_rules! prim {
    ($($t:ty, $signed:literal;)+) => {$(
        impl Wire for $t {
            const BYTES: usize = core::mem::size_of::<$t>();
            const SHAPE: u64 = mix(SEED, (Self::BYTES as u64) | ($signed << 8));
            fn put(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
                w.bytes(&self.to_le_bytes())
            }
            fn get(&mut self, r: &mut Reader<'_>) -> Result<(), CodecError> {
                *self = <$t>::from_le_bytes(r.array()?);
                Ok(())
            }
        }
    )+};
}

prim! {
    u8, 0; u16, 0; u32, 0; u64, 0;
    i8, 1; i16, 1; i32, 1; i64, 1;
}

impl<T: Wire, const K: usize> Wire for [T; K] {
    const BYTES: usize = T::BYTES * K;
    const SHAPE: u64 = mix(T::SHAPE, ARRAY);
    fn put(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
        self.iter().try_for_each(|x| x.put(w))
    }
    fn get(&mut self, r: &mut Reader<'_>) -> Result<(), CodecError> {
        self.iter_mut().try_for_each(|x| x.get(r))
    }
}

/// Wire forms of generated records: the fields in layout order, each
/// asserted at its generated offset, the whole asserted at its size.
macro_rules! record {
    ($($t:ty = $zero:expr => { $($f:ident),+ $(,)? })+) => {$(
        impl Wire for $t {
            const BYTES: usize = core::mem::size_of::<$t>();
            const SHAPE: u64 = {
                let z = $zero;
                let mut h = mix(SEED, RECORD);
                $( h = mix(h, shape_of(&z.$f)); )+
                h
            };
            fn put(&self, w: &mut Writer<'_>) -> Result<(), CodecError> {
                let Self { $($f),+ } = self;
                $( $f.put(w)?; )+
                Ok(())
            }
            fn get(&mut self, r: &mut Reader<'_>) -> Result<(), CodecError> {
                let Self { $($f),+ } = self;
                $( $f.get(r)?; )+
                Ok(())
            }
        }
        const _: () = {
            let z = $zero;
            let mut at = 0;
            $(
                assert!(
                    core::mem::offset_of!($t, $f) == at,
                    concat!(stringify!($t), ".", stringify!($f), ": wire order must follow the generated layout"),
                );
                at += bytes_of(&z.$f);
            )+
            assert!(at == core::mem::size_of::<$t>());
        };
    )+};
}

record! {
    BlobHeader = BlobHeader::ZERO => {
        magic, schema, level, seats, cr_edition, card_table_len, objects, hash
    }
    Header = Header::ZERO => {
        seat_fields, rng, next_ts, batch_next, spells_prev_active, spells_prev_max,
        day_night, options, planar_ctl, nest_depth, markers, marker_drop, slot_high, ce_clock,
        ce_watch, damaged
    }
    Seat = Seat::ZERO => {
        mana_pool, commander, life, poison, rad, energy, speed, designations, flags,
        team, range, hand_mod, life_mod, lands_played, adventures
    }
    SeatFacts = SeatFacts::ZERO => {
        turns_taken, ring_bearer, ring_level, room, dungeon, dungeons_done, start_life,
        experience, tickets, ctl_by, reserve
    }
    Slot = Slot::ZERO => {
        incarnation, card, face, zone, bits_owner, known, status, damage, timestamp,
        attached, stack_source, counters_0, counters_1, counters_2, spill, cast_x,
        cast_flags, stack_ability, targets_at, choice_at, pile, cast_as, down, base,
        origin, cmdr, ctl_base, attach_head, attach_next
    }
    ZoneHeader = ZoneHeader::ZERO => { start, len }
    ObjRef = ObjRef::NONE => { slot, incarnation }
    Lki = Lki::ZERO => { old, new_ref, from, to, bits_owner, refs, attached, chars_copy }
    LkiSpillPool = LkiSpillPool::ZERO => { free, used, high, reserve }
    LkiSpill = LkiSpill::ZERO => { next, kind, count, items }
    Control = Control::ZERO => {
        top, used, depth, flags, reserve, seat, answerer, dkind, dflags, frame, count
    }
    TurnPlan = TurnPlan::ZERO => {
        turn_no, active, cursor, bits_n_ins, step_no, skips, inserted, extra_turns
    }
    Pending = Pending::ZERO => {
        source, subject, ability, amount, batch, source_lki, subject_lki, controller,
        flags, group_at, reserve
    }
    Delayed = Delayed::ZERO => {
        source, named, routine, subject_filter, named_lki, expires, kind, qualifier,
        controller, flags, player, reserve, number
    }
    TrigMark = TrigMark::ZERO => { source, ability, bits_last_turn }
    Shield = Shield::ZERO => {
        recipient, source, remaining, source_filter, rider, bits_controller, flags
    }
    CeRecord = CeRecord::ZERO => {
        src, scope, ts, until, routine, part, layer, bits_controller, dur_kind, regs
    }
    Combatant = Combatant::ZERO => {
        obj, target, declared_target, flags, bits_band, defending, reserve
    }
    BlockPair = BlockPair::ZERO => { blocker, attacker }
    CounterCell = CounterCell::ZERO => { cell, stamp, next, slot }
    LinkedAbilityRecord = LinkedAbilityRecord::ZERO => { owner, link, value }
    Patch = Patch::ZERO => {
        parent, refs, template, power, toughness, flags, reserve
    }
    Pile = Pile::ZERO => {
        obj, len, flags, refs, comp_0_top, comp_1, comp_2, comp_3, comp_4, comp_5,
        comp_6, comp_7, comp_8, comp_9
    }
    Sticker = Sticker::ZERO => { obj, sticker, owner, sticker_kind, value, ts }
    Mark = Mark::ZERO => { buffer_at, top, used, decision, depth, cflags, reserve }
}

/// The mark section an L1 blob carries while an undo mark is open (12
/// "Decisions": L1 contents): tagged one past the last region, versioned by
/// the mark record's shape and the cursor's width; its length is the
/// cursor, the records in use and the four marks, so it varies.
pub const fn mark_section(regions: usize) -> Section {
    Section {
        tag: (regions + 1) as u16,
        version: fold16(mix(Mark::SHAPE, gx_state::journal::CURSOR_BYTES as u64)),
        bytes: 0,
        name: "mark_buffer",
    }
}

/// The section of store field `name`, at table position `i`, from its type.
pub const fn section<T: Wire>(i: usize, name: &'static str, _: &T) -> Section {
    Section {
        tag: (i + 1) as u16,
        version: fold16(T::SHAPE),
        bytes: T::BYTES,
        name,
    }
}

/// A sparse section carrying its `W` free-mask words followed by the live rows
/// of `[T; K]` in ascending order; `bytes` is the full-table maximum payload.
pub const fn sparse_section<T: Wire, const K: usize, const W: usize>(
    i: usize,
    name: &'static str,
    _: &[T; K],
    _: &[u32; W],
) -> Section {
    Section {
        tag: (i + 1) as u16,
        version: fold16(mix(mix(T::SHAPE, u32::SHAPE), SPARSE)),
        bytes: 4 * W + K * T::BYTES,
        name,
    }
}

/// The schema version of a section table: every tag and version, and
/// [`HISTORY_REV`] (12-blob-header.toml `schema`, D17).
pub const fn schema_of(sections: &[Section]) -> u16 {
    let mut h = mix(SEED, HISTORY_REV as u64);
    let mut i = 0;
    while i < sections.len() {
        h = mix(
            h,
            (sections[i].tag as u64) << 16 | sections[i].version as u64,
        );
        i += 1;
    }
    fold16(h)
}

/// Blob bytes of a section table: the header, then each frame and payload.
pub const fn blob_bytes(sections: &[Section]) -> usize {
    let mut n = BlobHeader::SIZE;
    let mut i = 0;
    while i < sections.len() {
        n += frame::SIZE + sections[i].bytes;
        i += 1;
    }
    n
}

/// The store's regions as sections, in ledger order. `#[ordered]` marks the
/// slot array, which the encoder writes in canonical order (the `canon`
/// hook, [`ObjectOrder`](crate::codec::ObjectOrder)); `pads` are the ledger's
/// padding rows, always zero, never sent; `mark` is the undo mark buffer,
/// sent after the regions only while a mark is open (an L1 blob,
/// [`mark_section`]).
macro_rules! store_sections {
    ($m:ident; pads: [$($pad:ident),*]; mark: $mark:ident;
     sparse: [($sp:ident, $sp_free:ident)];
     regions: [$($(#[$k:ident])? $f:ident),+ $(,)?]) => {
        #[doc = concat!("The sections of [`gx_state::store::", stringify!($m), "::Store`].")]
        pub mod $m {
            use super::{Section, section, sparse_section, schema_of, blob_bytes};
            use crate::codec::{
                CodecError, Get, Put, Reader, Writer, ObjectOrder, Ordered, OrderedBy,
                SparsePending, SparsePendingMut,
            };

            /// The store these sections carry.
            pub type Store = gx_state::store::$m::Store;
            /// Seats.
            pub const SEATS: u8 = gx_state::store::$m::N as u8;
            /// Slots.
            pub const SLOTS: usize = gx_state::store::$m::S;
            /// Sections in the blob.
            pub const COUNT: usize = [$(stringify!($f)),+].len();

            /// Every section, in store order.
            pub const SECTIONS: [Section; COUNT] = {
                let s = &Store::EMPTY;
                let mut out = [Section::NONE; COUNT];
                let mut i = 0;
                $( out[i] = store_sections!(@sec $($k)? i, stringify!($f), &s.$f, &s.$sp_free); i += 1; )+
                let _ = i;
                out
            };

            const _: () = {
                let i = super::PENDING_TAG as usize - 1;
                assert!(core::mem::offset_of!(Store, $sp) == [$(core::mem::offset_of!(Store, $f)),+][i]);
                let (rows, mask_bytes) = super::pending_dims(SEATS);
                assert!(rows == gx_state::store::$m::PENDING_ROWS);
                assert!(
                    mask_bytes + rows * gx_state::store::d08_triggers::Pending::SIZE
                        == SECTIONS[i].bytes
                );
            };

            /// The schema version (equal at every seat count).
            pub const SCHEMA: u16 = schema_of(&SECTIONS);
            /// Maximum bytes of an L0 blob of this store (a full pending table).
            pub const BYTES: usize = blob_bytes(&SECTIONS);

            // Sections follow the generated store's field order.
            const _: () = {
                let offs = [$(core::mem::offset_of!(Store, $f)),+];
                let mut i = 1;
                while i < offs.len() {
                    assert!(offs[i - 1] < offs[i], "store sections must follow the store's field order");
                    i += 1;
                }
            };

            /// Exact L0 byte length for `store` (only its live pending rows).
            pub fn encoded_bytes(store: &Store) -> usize {
                let used = crate::codec::used_pending_count(&store.$sp_free, store.$sp.len());
                BYTES - (store.$sp.len() - used) * gx_state::store::d08_triggers::Pending::SIZE
            }

            /// Writes every section; the slots through `order`, pending sparsely.
            pub fn put<O: ObjectOrder>(store: &Store, order: &O, w: &mut Writer<'_>) -> Result<(), CodecError> {
                let slots_at = store.slots.as_ptr().cast::<()>();
                let Store { $($f,)+ $sp_free, $($pad: _,)* $mark: _ } = store;
                let sparse_p = SparsePending($sp, $sp_free);
                let fields: [&dyn Put; COUNT] = [$( store_sections!(@put $($k)? $f, order, slots_at, sparse_p) ),+];
                crate::codec::put_all(&SECTIONS, &fields, w)
            }

            /// Reads every section over `store`, then zeroes the padding rows and
            /// empties the mark buffer: every byte of `store` is written.
            pub fn get(store: &mut Store, r: &mut Reader<'_>) -> Result<(), CodecError> {
                let Store { $($f,)+ $sp_free, $($pad: _,)* $mark: _ } = store;
                let mut sparse_p = SparsePendingMut($sp, $sp_free);
                let mut fields: [&mut dyn Get; COUNT] = [$( store_sections!(@get $($k)? $f, sparse_p) ),+];
                crate::codec::get_all(&SECTIONS, &mut fields, r)?;
                let Store { $($pad,)* $mark, .. } = store;
                $( $pad.fill(0); )*
                crate::codec::empty_marks($mark);
                // The live-duration counts are a function of the records:
                // recomputed, never trusted (06 "Durations", D-P3).
                let (clock, watch) = gx_state::event::verify::ce_live(&store.ce, &store.ce_free);
                store.header.ce_clock = clock;
                store.header.ce_watch = watch;
                store.header.damaged = gx_state::event::verify::damaged_of(&store.slots, SEATS as usize);
                Ok(())
            }

            /// Live objects: slots whose free bit is clear.
            pub fn objects(store: &Store) -> u16 {
                let free: u32 = store.free.iter().map(|w| w.count_ones()).sum();
                (SLOTS as u32).saturating_sub(free) as u16
            }
        }
    };
    (@sec sparse $i:ident, $name:expr, $f:expr, $free:expr) => { sparse_section($i, $name, $f, $free) };
    (@sec ordered $i:ident, $name:expr, $f:expr, $free:expr) => { section($i, $name, $f) };
    (@sec follows_slots $i:ident, $name:expr, $f:expr, $free:expr) => { section($i, $name, $f) };
    (@sec $i:ident, $name:expr, $f:expr, $free:expr) => { section($i, $name, $f) };
    (@put ordered $f:ident, $o:ident, $p:ident, $sp:ident) => { &Ordered($f, $o) };
    (@put follows_slots $f:ident, $o:ident, $p:ident, $sp:ident) => { &OrderedBy($f, $o, $p) };
    (@put sparse $f:ident, $o:ident, $p:ident, $sp:ident) => { &$sp };
    (@put $f:ident, $o:ident, $p:ident, $sp:ident) => { $f };
    (@get sparse $f:ident, $sp:ident) => { &mut $sp };
    (@get ordered $f:ident, $sp:ident) => { $f };
    (@get follows_slots $f:ident, $sp:ident) => { $f };
    (@get $f:ident, $sp:ident) => { $f };
}

macro_rules! store_layouts {
    ($($m:ident),+) => {$(
        store_sections! {
            $m;
            pads: [pad_slots, pad_order, pad_control, pad_end];
            mark: mark_buffer;
            sparse: [(pending, pending_free)];
            regions: [
                header, seats, seat_facts, cmd_damage, #[ordered] slots, #[follows_slots] facts, free, order, zones,
                lki, lki_free, lki_spill_pool, lki_spill, control, turn_plan, frames,
                #[sparse] pending, delayed, delayed_free, trig_records, trig_free,
                shields, shields_free, ce, ce_free, locked, locked_free, combat,
                combatants, block_pairs, targets, targets_free, counter_spill,
                counter_free, choices, choices_free, links, links_free, patches,
                patches_free, piles, piles_free, stickers, stickers_free, history,
            ]
        }
    )+};
}

store_layouts!(n2, n4, n8);
