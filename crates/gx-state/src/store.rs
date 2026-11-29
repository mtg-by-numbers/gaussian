//! `gx-state::store`: store and derived layouts, facets, slots, ObjRef, store records and pools.
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The store is one `#[repr(C)]`, pointer-free, `Copy` buffer whose regions are
//! 01's byte-ledger rows in ledger order ("Byte ledger", D1, D8); `derived` is
//! the second such buffer, holding every view (D1). Each seat count has its
//! own concrete layout module ([`n4`] at N=4, S=512; [`n8`] at N=8, S=1024),
//! because a region length such as S/8 is a const expression over the seat
//! count, which stable Rust cannot write inside one generic struct. Write
//! [`Store<N, S>`] and [`Derived<N, S>`]; they name the module's types.
//!
//! The store is `#[repr(C, align(64))]`. The ledger's padding rows are named
//! byte fields (`pad_slots`, `pad_control`, `pad_end`), so every region starts
//! aligned for its widest field, the hot regions of 14 ("Hot-region layout")
//! start on 64-byte lines, the total is a multiple of 64, and no byte of the
//! store is implicit padding. Const asserts in each layout module hold this.

// Store and derived records from docs/hld/layouts/ (tools/gen/layouts.py), one
// module per owner doc; generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));

/// An object: a slot at one incarnation (01, "Decisions": object identity).
/// A zone move bumps the slot's incarnation, so a reference to the old object
/// stops resolving (CR 400.7). Stored fields of type `ObjRef` hold it as the
/// u32 `slot | incarnation << 16`; the all-zero value never resolves.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ObjRef {
    /// The slot index.
    pub slot: u16,
    /// The slot's incarnation when the reference was taken.
    pub incarnation: u16,
}

impl ObjRef {
    /// No object: incarnation 0 is never live (zone fold skips it).
    pub const NONE: Self = Self {
        slot: 0,
        incarnation: 0,
    };

    /// The stored u32 form.
    pub const fn to_u32(self) -> u32 {
        self.slot as u32 | (self.incarnation as u32) << 16
    }

    /// From the stored u32 form.
    pub const fn from_u32(v: u32) -> Self {
        Self {
            slot: v as u16,
            incarnation: (v >> 16) as u16,
        }
    }
}

/// Resolves `r` against `slots` (01, "Algorithms": resolve): the slot index
/// when the slot is live and still at `r`'s incarnation, else `None`, so a
/// stale reference fails (CR 400.7, 608.2b). One load and one compare.
pub const fn resolve(slots: &[d01_store_identity_zones::Slot], r: ObjRef) -> Option<u16> {
    let i = r.slot as usize;
    if i < slots.len()
        && slots[i].incarnation == r.incarnation
        && slots[i].zone != crate::zone::NONE
    {
        Some(r.slot)
    } else {
        None
    }
}

/// u32 words of a pool's free mask: one bit per row, rounded up to whole
/// 8-byte words as the ledger counts them (01: "Every pool of rows carries a
/// free mask of one bit per row, counted in its bytes").
pub const fn mask_words(rows: usize) -> usize {
    rows.div_ceil(64) * 2
}

/// A free mask with the first `rows` bits set (every row free).
pub const fn free_mask<const W: usize>(rows: usize) -> [u32; W] {
    let mut m = [0u32; W];
    let mut i = 0;
    while i < rows {
        m[i / 32] |= 1 << (i % 32);
        i += 1;
    }
    m
}

/// Bytes that bring offset `off` up to a multiple of `align`: one padding row
/// of 01's ledger.
pub const fn pad_to(off: usize, align: usize) -> usize {
    off.next_multiple_of(align) - off
}

/// Seat count and slot count of a layout.
pub struct Dims<const N: usize, const S: usize>;

/// The concrete layouts of one (N, S) pair.
pub trait Layout {
    /// Seat count.
    const N: usize;
    /// Slot count.
    const S: usize;
    /// The store (01 ledger, "Store").
    type Store: Copy;
    /// `derived` (01 ledger, "derived").
    type Derived: Copy;
    /// `Scratch` (01 ledger, "Scratch"; 14, "Scratch").
    type Scratch;
}

/// The store at N seats and S slots: `Store<4, 512>` or `Store<8, 1024>`.
pub type Store<const N: usize, const S: usize> = <Dims<N, S> as Layout>::Store;
/// `derived` at N seats and S slots.
pub type Derived<const N: usize, const S: usize> = <Dims<N, S> as Layout>::Derived;

macro_rules! layout {
    ($m:ident, $n:literal, $s:literal) => {
        #[doc = concat!("Store and `derived` at N=", stringify!($n), ", S=", stringify!($s), " (01, \"Byte ledger\").")]
        pub mod $m {
            use super::d01_store_identity_zones::{CounterCell, Header, Lki, Seat, Slot};
            use crate::journal::MarkBuffer;
            use crate::rng::Xoshiro256;
            use super::d04_control_stack::{Control, TurnPlan};
            use super::d05_cast_resolve::LinkedAbilityRecord;
            use super::d06_layers::{CeRecord, LkiSpill, LkiSpillPool};
            use super::d07_replacement::Shield;
            use super::d08_triggers::{Delayed, Pending, TrigMark};
            use super::d10_combat::{BlockPair, Combatant};
            use super::d11_copy_faces::{Patch, Pile};
            use super::d15_everything_in::Sticker;
            use super::{ObjRef, free_mask, mask_words};
            use crate::zone::{self, END, FREE_SLOT, MoveError, Parts, Pos, ZoneHeader};
            use core::mem::{offset_of, size_of};

            /// Seat count.
            pub const N: usize = $n;
            /// Slot count.
            pub const S: usize = $s;
            /// Zone headers: 3N + 4 in use, 6N + 5 reserved (01, 15).
            pub const ZONES: usize = zone::header_count(N);
            /// Zone number to header index (01, "Records": `ZONE_HEADER_IDX`).
            pub static ZONE_HEADER_IDX: [u8; 256] = zone::header_index(N);
            /// Words of one S-bit slot set.
            pub const SET_WORDS: usize = S / 32;
            /// LKI records: 3S/16 (96 at four seats, 192 at eight). 01 "Bookkeeping
            /// worst cases": a 40-permanent board wipe's departures, plus one per
            /// delayed record (S/16) and 24 stack objects whose source has left.
            pub const LKI_ROWS: usize = 3 * S / 16;
            /// Pending trigger rows: 5S/16 (160 at four seats, 320 at eight). 01
            /// "Bookkeeping worst cases": a 40-permanent board wipe with four death
            /// triggers per permanent (its own and three that watch every death).
            pub const PENDING_ROWS: usize = 5 * S / 16;

            /// Header, seat records and commander damage: the bytes before `pad_slots`.
            const BEFORE_SLOTS: usize =
                size_of::<Header>() + size_of::<[Seat; N]>() + size_of::<[[u8; 2 * N]; N]>();
            /// Padding row that starts the slots on a 64-byte line (01 ledger; 14).
            pub const PAD_SLOTS: usize = super::pad_to(BEFORE_SLOTS, 64);
            /// Bytes before `pad_control`: slots up to the LKI spill pool.
            const BEFORE_CONTROL: usize = BEFORE_SLOTS
                + PAD_SLOTS
                + size_of::<[Slot; S]>()
                + size_of::<[u32; S / 32]>()
                + size_of::<[u16; S]>()
                + size_of::<[ZoneHeader; ZONES]>()
                + size_of::<[Lki; LKI_ROWS]>()
                + size_of::<[u32; mask_words(LKI_ROWS)]>()
                + size_of::<LkiSpillPool>()
                + size_of::<[LkiSpill; S / 8]>();
            /// Padding row that starts the control header on a 64-byte line (01 ledger; 14).
            pub const PAD_CONTROL: usize = super::pad_to(BEFORE_CONTROL, 64);
            /// Bytes before `pad_end`: the control header up to `history`.
            const BEFORE_END: usize = BEFORE_CONTROL
                + PAD_CONTROL
                + size_of::<Control>()
                + size_of::<TurnPlan>()
                + 6 * S
                + size_of::<MarkBuffer>()
                + size_of::<[Pending; PENDING_ROWS]>()
                + 4 * mask_words(PENDING_ROWS)
                + size_of::<[Delayed; S / 16]>()
                + 4 * mask_words(S / 16)
                + size_of::<[TrigMark; S / 8]>()
                + 4 * mask_words(S / 8)
                + size_of::<[Shield; S / 16]>()
                + 4 * mask_words(S / 16)
                + size_of::<[CeRecord; S / 4]>()
                + 4 * mask_words(S / 4)
                + 4 * SET_WORDS * 16
                + 4 * mask_words(16)
                + (16 + N)
                + size_of::<[Combatant; S / 4]>()
                + size_of::<[BlockPair; S / 4]>()
                + size_of::<[ObjRef; S / 2]>()
                + 4 * mask_words(S / 2)
                + size_of::<[CounterCell; S / 8]>()
                + 4 * mask_words(S / 8)
                + 4 * (S / 4)
                + 4 * mask_words(S / 4)
                + size_of::<[LinkedAbilityRecord; S / 4]>()
                + 4 * mask_words(S / 4)
                + size_of::<[Patch; S / 16]>()
                + 4 * mask_words(S / 16)
                + size_of::<[Pile; S / 32]>()
                + 4 * mask_words(S / 32)
                + size_of::<[Sticker; 8 * N]>()
                + 4 * (8 * N).div_ceil(32)
                + size_of::<[[u16; 64]; N]>();
            /// Padding row that makes the store a whole number of 64-byte lines (01 ledger).
            pub const PAD_END: usize = super::pad_to(BEFORE_END, 64);

            /// The store: canonical rules state only (D1), one region per row of
            /// 01's byte ledger, in ledger order. Pool regions are followed by
            /// their free masks (bit set = row free). The three `pad_*`
            /// fields are the ledger's padding rows, always zero.
            #[repr(C, align(64))]
            #[derive(Clone, Copy, PartialEq, Eq)]
            pub struct Store {
                /// Store header (01, "store header"): 64 B.
                pub header: Header,
                /// Seat records (01, 13): 96 B x N.
                pub seats: [Seat; N],
                /// Commander damage `[victim][2 x owner + index]` (13): 1 B x N x 2N.
                pub cmd_damage: [[u8; 2 * N]; N],
                /// Padding to the slots' line (32 B at four seats, 0 at eight).
                pub pad_slots: [u8; PAD_SLOTS],
                /// Slots, one object each (01): 64 B x S.
                pub slots: [Slot; S],
                /// Free bitmap, bit set = slot unused (01): 1 bit x S.
                pub free: [u32; S / 32],
                /// Zone order: every zone's segment, top first (01): 2 B x S.
                pub order: [u16; S],
                /// Zone headers (01, 15): 4 B x (9N + 9).
                pub zones: [ZoneHeader; ZONES],
                /// LKI records (01): 64 B x 3S/16.
                pub lki: [Lki; LKI_ROWS],
                /// LKI free mask.
                pub lki_free: [u32; mask_words(LKI_ROWS)],
                /// LKI spill pool header (06, D17): 8 B.
                pub lki_spill_pool: LkiSpillPool,
                /// LKI spill entries: 16 B x S/8.
                pub lki_spill: [LkiSpill; S / 8],
                /// Padding to the control header's line (52 B at four seats, 28 at eight).
                pub pad_control: [u8; PAD_CONTROL],
                /// Control header and decision record (04): 16 B.
                pub control: Control,
                /// The turn plan (04, CR 500.7 to 500.11): 48 B.
                pub turn_plan: TurnPlan,
                /// The frame byte stack (04, D7): 6 B x S.
                pub frames: [u8; 6 * S],
                /// Undo mark buffer: `UndoRec`s since the open marks and the
                /// mark stack of four (03, D6): 44,672 B + 4 x 16 B.
                pub mark_buffer: MarkBuffer,
                /// Pending triggers (08): 24 B x 5S/16.
                pub pending: [Pending; PENDING_ROWS],
                /// Pending free mask.
                pub pending_free: [u32; mask_words(PENDING_ROWS)],
                /// Delayed triggers (08, D1): 24 B x S/16.
                pub delayed: [Delayed; S / 16],
                /// Delayed free mask.
                pub delayed_free: [u32; mask_words(S / 16)],
                /// Trigger records: `last_turn`, `on_stack` (08, D1): 8 B x S/8.
                pub trig_records: [TrigMark; S / 8],
                /// Trigger record free mask.
                pub trig_free: [u32; mask_words(S / 8)],
                /// Prevention shields (07, D1): 16 B x S/16.
                pub shields: [Shield; S / 16],
                /// Shield free mask.
                pub shields_free: [u32; mask_words(S / 16)],
                /// `ce` records, effects from resolution (06): 28 B x S/4.
                pub ce: [CeRecord; S / 4],
                /// `ce` record free mask.
                pub ce_free: [u32; mask_words(S / 4)],
                /// Locked sets (06): S/32 u32 words x 16.
                pub locked: [[u32; SET_WORDS]; 16],
                /// Locked set free mask.
                pub locked_free: [u32; mask_words(16)],
                /// Combat header (10): 16 B plus one seat mask per seat (N
                /// form). The `CombatHeader` record is the four-seat form
                /// (20 B): the layout generator has no N-sized field.
                pub combat: [u8; 16 + N],
                /// Combatants (10): 16 B x S/4.
                pub combatants: [Combatant; S / 4],
                /// Block pairs (10): 4 B x S/4.
                pub block_pairs: [BlockPair; S / 4],
                /// Targets pool: ObjRefs a stack object targets (05): 4 B x S/2.
                pub targets: [ObjRef; S / 2],
                /// Targets free mask.
                pub targets_free: [u32; mask_words(S / 2)],
                /// Counter spill pool (01, "counter cell"): 12 B x S/8.
                pub counter_spill: [CounterCell; S / 8],
                /// Counter spill free mask.
                pub counter_free: [u32; mask_words(S / 8)],
                /// Choice pool: modes, chosen values (05): 4 B x S/4.
                pub choices: [u32; S / 4],
                /// Choice free mask.
                pub choices_free: [u32; mask_words(S / 4)],
                /// Linked-ability records, CR 607 (05): 8 B x S/4.
                pub links: [LinkedAbilityRecord; S / 4],
                /// Linked-ability free mask.
                pub links_free: [u32; mask_words(S / 4)],
                /// Patch pool: copy exceptions (11): 24 B x S/16.
                pub patches: [Patch; S / 16],
                /// Patch free mask.
                pub patches_free: [u32; mask_words(S / 16)],
                /// Pile pool: merged and melded permanents (11): 48 B x S/32.
                pub piles: [Pile; S / 32],
                /// Pile free mask.
                pub piles_free: [u32; mask_words(S / 32)],
                /// Sticker pool, reserved (15, D24, CR 123): 16 B x 8N.
                pub stickers: [Sticker; 8 * N],
                /// Sticker free mask: one bit per record, in u32 words as the
                /// ledger counts it (4 B at four seats).
                pub stickers_free: [u32; (8 * N).div_ceil(32)],
                /// This-turn tallies, `Tally` (03): 2 B x 64 x N.
                pub history: [[u16; 64]; N],
                /// Padding to a whole line (16 B at four seats, 24 at eight).
                pub pad_end: [u8; PAD_END],
            }

            // The ledger's padding rows are the only padding: no implicit
            // byte, hot regions on 64-byte lines (14), a whole number of lines.
            const _: () = {
                assert!(size_of::<Store>() == BEFORE_END + PAD_END);
                assert!(size_of::<Store>() % 64 == 0);
                assert!(offset_of!(Store, seats) % 64 == 0);
                assert!(offset_of!(Store, slots) % 64 == 0);
                assert!(offset_of!(Store, order) % 64 == 0);
                assert!(offset_of!(Store, zones) % 64 == 0);
                assert!(offset_of!(Store, control) % 64 == 0);
                assert!(offset_of!(Store, turn_plan) == offset_of!(Store, control) + 16);
                assert!(offset_of!(Store, frames) == offset_of!(Store, turn_plan) + TurnPlan::SIZE);
                assert!(offset_of!(Store, frames) % 8 == 0);
                assert!(offset_of!(Store, pad_control) == BEFORE_CONTROL);
            };

            impl Store {
                /// A store with no objects: every slot free in zone `NONE`,
                /// every pool row free, every segment empty, each seat's
                /// identity defaults (team = itself, range unlimited; 15).
                pub const EMPTY: Self = {
                    let mut seats = [Seat::ZERO; N];
                    let mut i = 0;
                    while i < N {
                        seats[i].team = i as u8;
                        seats[i].range = 0xFF;
                        i += 1;
                    }
                    let mut counter_spill = [CounterCell::ZERO; S / 8];
                    let mut c = 0;
                    while c < S / 8 {
                        counter_spill[c].next = END;
                        c += 1;
                    }
                    Self {
                        header: Header::ZERO,
                        seats,
                        cmd_damage: [[0; 2 * N]; N],
                        pad_slots: [0; PAD_SLOTS],
                        slots: [FREE_SLOT; S],
                        free: free_mask(S),
                        order: [END; S],
                        zones: [ZoneHeader::ZERO; ZONES],
                        lki: [Lki::ZERO; LKI_ROWS],
                        lki_free: free_mask(LKI_ROWS),
                        lki_spill_pool: LkiSpillPool::ZERO,
                        lki_spill: [LkiSpill::ZERO; S / 8],
                        pad_control: [0; PAD_CONTROL],
                        control: Control::ZERO,
                        turn_plan: TurnPlan::ZERO,
                        frames: [0; 6 * S],
                        mark_buffer: MarkBuffer::ZERO,
                        pending: [Pending::ZERO; PENDING_ROWS],
                        pending_free: free_mask(PENDING_ROWS),
                        delayed: [Delayed::ZERO; S / 16],
                        delayed_free: free_mask(S / 16),
                        trig_records: [TrigMark::ZERO; S / 8],
                        trig_free: free_mask(S / 8),
                        shields: [Shield::ZERO; S / 16],
                        shields_free: free_mask(S / 16),
                        ce: [CeRecord::ZERO; S / 4],
                        ce_free: free_mask(S / 4),
                        locked: [[0; SET_WORDS]; 16],
                        locked_free: free_mask(16),
                        combat: [0; 16 + N],
                        combatants: [Combatant::ZERO; S / 4],
                        block_pairs: [BlockPair::ZERO; S / 4],
                        targets: [ObjRef::NONE; S / 2],
                        targets_free: free_mask(S / 2),
                        counter_spill,
                        counter_free: free_mask(S / 8),
                        choices: [0; S / 4],
                        choices_free: free_mask(S / 4),
                        links: [LinkedAbilityRecord::ZERO; S / 4],
                        links_free: free_mask(S / 4),
                        patches: [Patch::ZERO; S / 16],
                        patches_free: free_mask(S / 16),
                        piles: [Pile::ZERO; S / 32],
                        piles_free: free_mask(S / 32),
                        stickers: [Sticker::ZERO; 8 * N],
                        stickers_free: free_mask(8 * N),
                        history: [[0; 64]; N],
                        pad_end: [0; PAD_END],
                    }
                };

                /// The store header, by value.
                pub const fn header(&self) -> Header {
                    self.header
                }

                /// Replaces the store header.
                pub const fn set_header(&mut self, h: Header) {
                    self.header = h;
                }

                /// The game's generator from the header's `rng` bytes (03), by
                /// value; `None` while the state is all zero (not yet seeded).
                pub const fn rng(&self) -> Option<Xoshiro256> {
                    let b = self.header.rng;
                    Xoshiro256::from_bytes(&b)
                }

                /// Writes the generator's state into the header's `rng` bytes.
                pub const fn set_rng(&mut self, r: &Xoshiro256) {
                    self.header.rng = r.to_bytes();
                }

                /// Resolves an ObjRef (01, "Algorithms": resolve; CR 400.7).
                pub const fn resolve(&self, r: ObjRef) -> Option<u16> {
                    super::resolve(&self.slots, r)
                }

                /// The ObjRef of the object now in `slot`, if the slot is live.
                pub const fn obj(&self, slot: u16) -> Option<ObjRef> {
                    let i = slot as usize;
                    if i < S && self.slots[i].zone != zone::NONE {
                        Some(ObjRef { slot, incarnation: self.slots[i].incarnation })
                    } else {
                        None
                    }
                }

                /// Zone `z`'s slots, top first (01, "Decisions": zone order).
                pub fn zone_slots(&self, z: u8) -> &[u16] {
                    zone::segment(&self.order, &self.zones, &ZONE_HEADER_IDX, z)
                }

                /// The lowest free slot, or `None` when all S are live (01,
                /// "Failure modes": more than S objects is a capacity stall).
                pub fn alloc_slot(&self) -> Option<u16> {
                    (0..S).find(|&i| zone::bit(&self.free, i)).map(|i| i as u16)
                }

                /// The regions a zone fold works on (zone.rs).
                pub fn parts(&mut self) -> Parts<'_> {
                    Parts {
                        n: N,
                        slots: &mut self.slots,
                        free: &mut self.free,
                        order: &mut self.order,
                        zones: &mut self.zones,
                        index: &ZONE_HEADER_IDX,
                        next_ts: &mut self.header.next_ts,
                        seats: &mut self.seats,
                        counter_spill: &mut self.counter_spill,
                        counter_free: &mut self.counter_free,
                        locked: self.locked.as_flattened_mut(),
                    }
                }

                /// The store-side `ZoneMove` fold (01, "Algorithms"; carry
                /// table; D20): see [`Parts::zone_move`].
                pub fn zone_move(
                    &mut self,
                    slot: u16,
                    from: u8,
                    to: u8,
                    pos: Pos,
                    cause: zone::Cause,
                ) -> Result<ObjRef, MoveError> {
                    self.parts().zone_move(slot, from, to, pos, cause)
                }

                /// Brings a card or token into the game (03, cause `Create`;
                /// CR 111.1, 114.1): writes the physical fields of free `slot`,
                /// then folds a move from `NONE` to `to`.
                pub fn create(
                    &mut self,
                    slot: u16,
                    card: u16,
                    face: u8,
                    owner: u8,
                    to: u8,
                    pos: Pos,
                ) -> Result<ObjRef, MoveError> {
                    let i = slot as usize;
                    if i >= S {
                        return Err(MoveError::BadSlot);
                    }
                    if !zone::bit(&self.free, i) {
                        return Err(MoveError::NotFree);
                    }
                    self.slots[i].card = card;
                    self.slots[i].face = face;
                    self.slots[i].set_owner(owner);
                    self.zone_move(slot, zone::NONE, to, pos, zone::Cause::Create)
                }

                /// The `Draw` fold (03): see [`Parts::draw`].
                pub fn draw(&mut self, seat: usize) -> Result<Option<ObjRef>, MoveError> {
                    self.parts().draw(seat)
                }

                /// The `PushSpell` fold (03): see [`Parts::push_spell`].
                pub fn push_spell(&mut self, slot: u16) -> Result<ObjRef, MoveError> {
                    self.parts().push_spell(slot)
                }
            }

            /// `derived`: every view, cache, dirty bit and generation (D1),
            /// one region per row of 01's ledger, in ledger order. View
            /// internals belong to `gx-view` and come later, so each region is
            /// a named byte array of its ledger size. The `pad_*` fields are
            /// the ledger's padding rows: every region starts on 8 bytes and
            /// the total is a multiple of 8.
            #[repr(C, align(8))]
            #[derive(Clone, Copy, PartialEq, Eq)]
            pub struct Derived {
                /// u64 facet mask per slot and per seat (03): 8 B x (S + N).
                pub dirty: [u8; 8 * (S + N)],
                /// 64 facets and 16 views, u32 (03, D11): 4 B x 80.
                pub generations: [u8; 4 * 80],
                /// One `ChEntry` per slot (06, D9): 48 B x S.
                pub chars: [u8; 48 * S],
                /// `chars` spill (06): 16 B x S/2.
                pub chars_spill: [u8; 16 * (S / 2)],
                /// `ce` entries (06): 32 B x S/2.
                pub ce_entries: [u8; 32 * (S / 2)],
                /// `ce` member sets (06): S bits x 32.
                pub ce_members: [u8; (S / 8) * 32],
                /// `ce` orders, pairs and `ReadIndex` (06): 14 B per entry.
                pub ce_orders: [u8; 14 * (S / 2)],
                /// `repl_index` (07): 16 B x S/4 entries plus buckets.
                pub repl_index: [u8; super::index_bytes(S / 4, S)],
                /// Padding to 8 bytes after `repl_index` (6 B).
                pub pad_repl: [u8; PAD_REPL],
                /// `trig_index` (08): 16 B x S/2 entries plus buckets.
                pub trig_index: [u8; super::index_bytes(S / 2, S)],
                /// Padding to 8 bytes after `trig_index` (6 B).
                pub pad_trig: [u8; PAD_TRIG],
                /// `sba_cand` (09): 4 + 23 x S/8 + 6 + 4 x S/8.
                pub sba_cand: [u8; SBA_CAND],
                /// Padding to 8 bytes after `sba_cand` (6 B).
                pub pad_sba: [u8; PAD_SBA],
                /// `mana_potential` (05): 1,568 B x N + 4 B x S.
                pub mana_potential: [u8; 1568 * N + 4 * S],
                /// `cast_cand` (05): 32 B x S/2.
                pub cast_cand: [u8; 32 * (S / 2)],
                /// `seat_view` (01): 128 B x N.
                pub seat_view: [u8; 128 * N],
            }

            /// Bytes of `sba_cand` (09): 4 + 23 x S/8 + 6 + 4 x S/8.
            pub const SBA_CAND: usize = 4 + 23 * (S / 8) + 6 + 4 * (S / 8);
            /// Padding row after `repl_index` (01 ledger).
            pub const PAD_REPL: usize = super::pad_to(super::index_bytes(S / 4, S), 8);
            /// Padding row after `trig_index` (01 ledger).
            pub const PAD_TRIG: usize = super::pad_to(super::index_bytes(S / 2, S), 8);
            /// Padding row after `sba_cand` (01 ledger).
            pub const PAD_SBA: usize = super::pad_to(SBA_CAND, 8);

            // Every `derived` region starts on 8 bytes; the total is a multiple of 8.
            const _: () = {
                assert!(offset_of!(Derived, trig_index) % 8 == 0);
                assert!(offset_of!(Derived, sba_cand) % 8 == 0);
                assert!(offset_of!(Derived, mana_potential) % 8 == 0);
                assert!(size_of::<Derived>() % 8 == 0);
                assert!(size_of::<Derived>() == offset_of!(Derived, seat_view) + 128 * N);
            };

            impl Derived {
                /// Every byte zero.
                pub const ZERO: Self = Self {
                    dirty: [0; 8 * (S + N)],
                    generations: [0; 4 * 80],
                    chars: [0; 48 * S],
                    chars_spill: [0; 16 * (S / 2)],
                    ce_entries: [0; 32 * (S / 2)],
                    ce_members: [0; (S / 8) * 32],
                    ce_orders: [0; 14 * (S / 2)],
                    repl_index: [0; super::index_bytes(S / 4, S)],
                    pad_repl: [0; PAD_REPL],
                    trig_index: [0; super::index_bytes(S / 2, S)],
                    pad_trig: [0; PAD_TRIG],
                    sba_cand: [0; SBA_CAND],
                    pad_sba: [0; PAD_SBA],
                    mana_potential: [0; 1568 * N + 4 * S],
                    cast_cand: [0; 32 * (S / 2)],
                    seat_view: [0; 128 * N],
                };
            }
        }

        impl Layout for Dims<$n, $s> {
            const N: usize = $n;
            const S: usize = $s;
            type Store = $m::Store;
            type Derived = $m::Derived;
            type Scratch = crate::scratch::$m::Scratch;
        }
    };
}

/// Bytes of a `repl_index` or `trig_index` with `e` entries at S slots, as
/// 01's ledger counts them (07, 08 part tables): 16 B entries, E-bit live set,
/// 128 E-bit buckets (one per bucket id, `event::bucket::MAX`), the u128
/// kind mask (D24), the u16 `zq` zone-move class
/// mask, u16 `by_object` per slot and u16 `next` per entry.
pub const fn index_bytes(e: usize, s: usize) -> usize {
    16 * e + e / 8 + crate::event::bucket::MAX * (e / 8) + 16 + 2 + 2 * s + 2 * e
}

layout!(n4, 4, 512);
layout!(n8, 8, 1024);
