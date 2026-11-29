//! `gx-state::zone`: zone membership, segments and order (CR 400).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Zones are numbered as 01's "Records" and 03's "Zone numbers" give them, a
//! zone's slots are one segment of the store's order array (01, "Decisions":
//! zone order), and the store-side `ZoneMove` fold lives here (01,
//! "Algorithms"). Segment index 0 is the top of a zone: the top card of a
//! library, the top object of the stack. Everything works on borrowed store
//! regions ([`Parts`]), so one body serves every seat count; nothing allocates.

use crate::store::ObjRef;
use crate::store::d01_store_identity_zones::{CounterCell, Seat, Slot};

/// A slot in no zone: free, or ceased to exist (01, `ZoneMove` causes `Create`
/// and `Cease`). Also the zone-header index of an unused zone number.
pub const NONE: u8 = 0xFF;

/// The no-link value of a u16 slot or cell index (01: counter cell `next`).
pub const END: u16 = 0xFFFF;

/// Seat `s`'s library (03, "Zone numbers": library, hand, graveyard per seat).
pub const fn library(s: usize) -> u8 {
    (3 * s) as u8
}
/// Seat `s`'s hand.
pub const fn hand(s: usize) -> u8 {
    (3 * s + 1) as u8
}
/// Seat `s`'s graveyard.
pub const fn graveyard(s: usize) -> u8 {
    (3 * s + 2) as u8
}
/// The battlefield at `n` seats.
pub const fn battlefield(n: usize) -> u8 {
    (3 * n) as u8
}
/// The stack at `n` seats.
pub const fn stack(n: usize) -> u8 {
    (3 * n + 1) as u8
}
/// Exile at `n` seats.
pub const fn exile(n: usize) -> u8 {
    (3 * n + 2) as u8
}
/// The command zone at `n` seats.
pub const fn command(n: usize) -> u8 {
    (3 * n + 3) as u8
}
/// Reserved: ante (CR 407; 01 "Reserved capacity", 15).
pub const ANTE: u8 = 64;
/// Reserved: cards a subgame holds aside (CR 730).
pub const SUBGAME_HELD: u8 = 65;
/// Reserved: the first of the extra stacks 2 to 4 (66 to 68).
pub const EXTRA_STACK: u8 = 66;
/// Reserved per-seat blocks: zone `PER_SEAT_BLOCK + 16 b + s` for block `b`.
pub const PER_SEAT_BLOCK: u8 = 80;

/// What kind of zone a zone number is; reserved zones keep their own kinds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoneKind {
    /// CR 401.
    Library,
    /// CR 402.
    Hand,
    /// CR 404.
    Graveyard,
    /// CR 403.
    Battlefield,
    /// CR 405; extra stacks 2 to 4 too.
    Stack,
    /// CR 406.
    Exile,
    /// CR 408.
    Command,
    /// Reserved, CR 407.
    Ante,
    /// Reserved, CR 730.
    SubgameHeld,
    /// Reserved per-seat block 0 (CR 718).
    AttractionDeck,
    /// Reserved per-seat block 1 (CR 701.51, 701.52).
    Junkyard,
    /// Reserved per-seat block 2 (CR 314).
    SchemeDeck,
    /// Reserved per-seat block 3 (CR 311, 901).
    PlanarDeck,
    /// Reserved per-seat block 4 (CR 701.45).
    ContraptionDeck,
    /// Reserved per-seat block 5.
    Scrapheap,
    /// Zone `NONE`, or a number no zone has.
    None,
}

impl ZoneKind {
    /// Public zones show every object to every seat (CR 400.2); a hidden one
    /// does not. A deck-like reserved zone is hidden, like a library.
    pub const fn is_public(self) -> bool {
        matches!(
            self,
            ZoneKind::Graveyard
                | ZoneKind::Battlefield
                | ZoneKind::Stack
                | ZoneKind::Exile
                | ZoneKind::Command
                | ZoneKind::Ante
                | ZoneKind::Junkyard
                | ZoneKind::Scrapheap
        )
    }
}

/// The kind of zone number `z` at `n` seats.
pub const fn kind(z: u8, n: usize) -> ZoneKind {
    let zi = z as usize;
    if zi < 3 * n {
        return match zi % 3 {
            0 => ZoneKind::Library,
            1 => ZoneKind::Hand,
            _ => ZoneKind::Graveyard,
        };
    }
    if zi == 3 * n {
        return ZoneKind::Battlefield;
    }
    if zi == 3 * n + 1 {
        return ZoneKind::Stack;
    }
    if zi == 3 * n + 2 {
        return ZoneKind::Exile;
    }
    if zi == 3 * n + 3 {
        return ZoneKind::Command;
    }
    match z {
        ANTE => ZoneKind::Ante,
        SUBGAME_HELD => ZoneKind::SubgameHeld,
        66..=68 => ZoneKind::Stack,
        80..=175 if ((zi - 80) % 16) < n => match (zi - 80) / 16 {
            0 => ZoneKind::AttractionDeck,
            1 => ZoneKind::Junkyard,
            2 => ZoneKind::SchemeDeck,
            3 => ZoneKind::PlanarDeck,
            4 => ZoneKind::ContraptionDeck,
            _ => ZoneKind::Scrapheap,
        },
        _ => ZoneKind::None,
    }
}

/// Zone headers at `n` seats: 3N + 4 in use and 6N + 5 reserved (01 ledger).
pub const fn header_count(n: usize) -> usize {
    9 * n + 9
}

/// `ZONE_HEADER_IDX` for `n` seats (01, "Records"): zone number to dense
/// header index, `NONE` for an unused number. Numbers 0 to 3N+3 map to
/// themselves, 64 to 68 to 3N+4 to 3N+8, and seat `s` of per-seat block `b`
/// (zone 80 + 16b + s) to 3N+9 + bN + s.
pub const fn header_index(n: usize) -> [u8; 256] {
    let mut t = [NONE; 256];
    let mut z = 0;
    while z < 3 * n + 4 {
        t[z] = z as u8;
        z += 1;
    }
    let mut r = 0;
    while r < 5 {
        t[64 + r] = (3 * n + 4 + r) as u8;
        r += 1;
    }
    let mut b = 0;
    while b < 6 {
        let mut s = 0;
        while s < n {
            t[80 + 16 * b + s] = (3 * n + 9 + b * n + s) as u8;
            s += 1;
        }
        b += 1;
    }
    t
}

/// One zone's segment of the order array: 4 bytes (01 ledger, zone headers).
/// Segments tile the order array in header order with no gaps.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ZoneHeader {
    /// First order entry of the segment.
    pub start: u16,
    /// Slots in the zone.
    pub len: u16,
}

impl ZoneHeader {
    /// An empty segment at the start of the order array.
    pub const ZERO: Self = Self { start: 0, len: 0 };
}

/// Where a moved object goes in its new zone (01, "Algorithms": top, bottom,
/// Nth from top (CR 401.7), or an owner-chosen place (401.4, 404.3) that the
/// decision has already turned into an index).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pos {
    /// Index 0.
    Top,
    /// After the last object.
    Bottom,
    /// `n` objects above it; past the bottom it goes to the bottom (CR 401.7).
    FromTop(u16),
}

/// `ZoneMove` causes, in 03's order ("ZoneMove causes", u8, at most 32).
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cause {
    /// Put, return or move by an effect (CR 400.6).
    Effect = 0,
    /// CR 701.8.
    Destroy = 1,
    /// CR 701.21.
    Sacrifice = 2,
    /// CR 701.13.
    Exile = 3,
    /// CR 701.9.
    Discard = 4,
    /// CR 701.17.
    Mill = 5,
    /// CR 701.6.
    Counter = 6,
    /// A spell leaves the stack as it resolves (CR 608.2n, 608.3).
    Resolve = 7,
    /// A land is played (CR 305.1).
    Play = 8,
    /// Moved to pay a cost (CR 601.2h).
    Cost = 9,
    /// A state-based action (CR 704.5).
    Sba = 10,
    /// Exiled because its controller left the game (CR 800.4a).
    Leave = 11,
    /// Brought into the game from zone `NONE` (CR 111.1, 114.1).
    Create = 12,
    /// Ceases to exist, to zone `NONE` (CR 111.7, 800.4a).
    Cease = 13,
    /// Two cards become one melded permanent (CR 701.42, 712.4).
    Meld = 14,
}

impl Cause {
    /// The cause with this code, if defined.
    pub const fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Effect,
            1 => Self::Destroy,
            2 => Self::Sacrifice,
            3 => Self::Exile,
            4 => Self::Discard,
            5 => Self::Mill,
            6 => Self::Counter,
            7 => Self::Resolve,
            8 => Self::Play,
            9 => Self::Cost,
            10 => Self::Sba,
            11 => Self::Leave,
            12 => Self::Create,
            13 => Self::Cease,
            14 => Self::Meld,
            _ => return None,
        })
    }
}

/// Why a fold did nothing. The store is unchanged when one is returned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MoveError {
    /// The slot index is past S.
    BadSlot,
    /// `from` is not the slot's current zone.
    NotInZone,
    /// A zone number with no header at this seat count.
    BadZone,
    /// `Create` without from `NONE`, `Cease` without to `NONE`, or the reverse.
    BadCause,
    /// `Create` on a slot that is not free.
    NotFree,
    /// A seat at or above N (`Draw`'s seat nibble, 15 = none, included).
    BadSeat,
}

/// Slot `status` bits, in 01's order ("Records").
pub mod status {
    /// Tapped.
    pub const TAPPED: u16 = 1 << 0;
    /// Flipped (CR 710).
    pub const FLIPPED: u16 = 1 << 1;
    /// Face down.
    pub const FACE_DOWN: u16 = 1 << 2;
    /// Phased out (CR 110.5).
    pub const PHASED_OUT: u16 = 1 << 3;
    /// A token (CR 111).
    pub const TOKEN: u16 = 1 << 4;
    /// A copy of a spell or card (CR 707.10).
    pub const COPY: u16 = 1 << 5;
    /// Summoning sick (CR 302.6).
    pub const SICK: u16 = 1 << 6;
    /// Transformed (CR 712).
    pub const TRANSFORMED: u16 = 1 << 7;
    /// Attacking.
    pub const ATTACKING: u16 = 1 << 8;
    /// Blocking.
    pub const BLOCKING: u16 = 1 << 9;
    /// Revealed on top of a library (CR 401.5).
    pub const REVEALED: u16 = 1 << 10;
    /// Face down in a pile (CR 406.4).
    pub const PILE_DOWN: u16 = 1 << 11;
    /// Dealt damage by a source with deathtouch since damage was last cleared
    /// (CR 704.5h; facet `DEATHTOUCHED`, written by `MarkDamage` and `ClearDamage`).
    pub const DEATHTOUCHED: u16 = 1 << 12;
    /// The bits a zone move keeps: what the object is, not what happened to
    /// it. A token stays a token until it ceases to exist (CR 111.7, 111.8),
    /// and a spell copy stays a copy (CR 707.10a).
    pub const CARRIED: u16 = TOKEN | COPY;
}

/// Seat `flags` bit 0: drew from an empty library (CR 704.5b, written by `Draw`).
pub const DREW_EMPTY: u8 = 1;

/// The store regions a zone fold reads and writes, borrowed from one store.
pub struct Parts<'a> {
    /// Seat count N.
    pub n: usize,
    /// The slots.
    pub slots: &'a mut [Slot],
    /// The free bitmap, one bit per slot, set when the slot is free.
    pub free: &'a mut [u32],
    /// The order array; entries past the last segment are `END`.
    pub order: &'a mut [u16],
    /// The zone headers, in dense header order.
    pub zones: &'a mut [ZoneHeader],
    /// Zone number to header index for this N.
    pub index: &'a [u8; 256],
    /// The store header's next CR 613.7 timestamp.
    pub next_ts: &'a mut u32,
    /// The store header's slot high-water mark (01 "Slot high-water
    /// mark"): one past the highest slot allocated this game.
    pub slot_high: &'a mut u16,
    /// The seat records.
    pub seats: &'a mut [Seat],
    /// The counter spill pool's cells and free mask (set when free).
    pub counter_spill: &'a mut [CounterCell],
    /// Counter spill free mask.
    pub counter_free: &'a mut [u32],
    /// The 16 locked sets, each S/32 words, flattened.
    pub locked: &'a mut [u32],
}

/// Is bit `i` of a bitmap set.
pub const fn bit(words: &[u32], i: usize) -> bool {
    words[i / 32] & (1 << (i % 32)) != 0
}

/// Sets or clears bit `i` of a bitmap.
pub fn set_bit(words: &mut [u32], i: usize, on: bool) {
    let m = 1u32 << (i % 32);
    if on {
        words[i / 32] |= m;
    } else {
        words[i / 32] &= !m;
    }
}

/// Order entries in use: the end of the last segment.
pub fn used(zones: &[ZoneHeader]) -> usize {
    zones
        .last()
        .map_or(0, |h| h.start as usize + h.len as usize)
}

/// The header index of zone `z`, if it has one.
pub fn header_of(index: &[u8; 256], z: u8) -> Option<usize> {
    match index[z as usize] {
        NONE => None,
        h => Some(h as usize),
    }
}

/// Zone `z`'s slots, top first (01, "Decisions": iteration is a slice).
#[inline]
pub fn segment<'o>(order: &'o [u16], zones: &[ZoneHeader], index: &[u8; 256], z: u8) -> &'o [u16] {
    match header_of(index, z) {
        Some(h) => {
            let s = zones[h].start as usize;
            &order[s..s + zones[h].len as usize]
        }
        None => &[],
    }
}

/// Inserts `slot` into segment `h` at index `p` (clamped to its length),
/// keeping every other entry's order: one `memmove` of the order tail, then
/// each later segment's start moves by one (01, "Algorithms": link).
pub fn insert(order: &mut [u16], zones: &mut [ZoneHeader], h: usize, p: usize, slot: u16) {
    let end = used(zones);
    let p = p.min(zones[h].len as usize);
    let at = zones[h].start as usize + p;
    order.copy_within(at..end, at + 1);
    order[at] = slot;
    zones[h].len += 1;
    for z in &mut zones[h + 1..] {
        z.start += 1;
    }
}

/// Removes the entry at index `p` of segment `h`, keeping every other entry's
/// order (01, "Algorithms": unlink). Returns the slot it held.
pub fn remove(order: &mut [u16], zones: &mut [ZoneHeader], h: usize, p: usize) -> u16 {
    let end = used(zones);
    let at = zones[h].start as usize + p;
    let slot = order[at];
    order.copy_within(at + 1..end, at);
    order[end - 1] = END;
    zones[h].len -= 1;
    for z in &mut zones[h + 1..] {
        z.start -= 1;
    }
    slot
}

/// The index of `slot` within segment `h`.
pub fn position(order: &[u16], zones: &[ZoneHeader], h: usize, slot: u16) -> Option<usize> {
    let s = zones[h].start as usize;
    order[s..s + zones[h].len as usize]
        .iter()
        .position(|&x| x == slot)
}

/// A slot no object holds: zone `NONE`, no subgame origin (15), no counter
/// spill cell. Its incarnation is the caller's to keep.
pub const FREE_SLOT: Slot = {
    let mut s = Slot::ZERO;
    s.zone = NONE;
    s.origin = END;
    s.spill = END;
    s
};

/// A free counter spill cell: as `Store::EMPTY` lays it, with no next link.
pub const FREE_CELL: CounterCell = CounterCell {
    cell: 0,
    stamp: 0,
    next: END,
    slot: 0,
};

/// Whether a `ZoneMove` from zone `z` back into `z` moves the object within
/// the segment: the library, a graveyard and the stack are ordered, so the
/// position applies (CR 401.4, 404.1, 405.1); in every other zone the order
/// means nothing and only the incarnation changes (CR 400.8 to 400.10).
pub const fn repositions(z: u8, n: usize) -> bool {
    z != NONE
        && matches!(
            kind(z, n),
            ZoneKind::Library | ZoneKind::Graveyard | ZoneKind::Stack
        )
}

/// A new incarnation: one more, skipping 0, so an all-zero ObjRef never
/// resolves (01, "Failure modes": incarnation wrap).
pub const fn next_incarnation(i: u16) -> u16 {
    match i.wrapping_add(1) {
        0 => 1,
        x => x,
    }
}

/// The seats that know a slot's identity after it enters zone `to` (01,
/// "Algorithms"): every seat in a public zone, the owner in its hand, no seat
/// in any other hidden zone (CR 400.2, 402.3).
pub const fn known_after(to: ZoneKind, owner: u8, n: usize) -> u8 {
    if to.is_public() {
        ((1u32 << n) - 1) as u8
    } else if matches!(to, ZoneKind::Hand) {
        1 << owner
    } else {
        0
    }
}

/// The slot as the new object after a move from `from` to `to` (D20, 01's
/// carry table). Physical fields (`card`, `face`, `owner`, `origin`, `cmdr`)
/// stay; `incarnation`, `zone`, `known` and `attach_head` are the slot's;
/// every transient field resets to its 110.5b default, except:
///
/// - the `TOKEN` and `COPY` status bits and the copiable values `base`, which
///   say what the object is (CR 111.7, 707.10a);
/// - `cast_x` and `cast_flags` from the stack to the battlefield (CR 400.7a
///   to 400.7d).
///
/// The controller resets to the owner (CR 110.2, 108.4a).
pub const fn reset_transient(old: &Slot, from: ZoneKind, to: ZoneKind) -> Slot {
    let mut s = FREE_SLOT;
    s.incarnation = old.incarnation;
    s.zone = old.zone;
    s.known = old.known;
    s.card = old.card;
    // CR 400.7, 712.6a, 716.4: a new object shows its main face, except a
    // spell that resolves (712.10, 716.3b), a token or copy, whose face is
    // what it is (707.8a), and an object coming into the game (its face is
    // the `Create` operand).
    let keep = old.status & status::CARRIED != 0
        || old.zone == NONE
        || (matches!(from, ZoneKind::Stack) && matches!(to, ZoneKind::Battlefield));
    s.face = if keep { old.face } else { 0 };
    s.set_owner(old.owner());
    // CR 110.2a, 608.3: a resolving permanent spell enters under its
    // controller's control, the spell's controller (110.2); any other move
    // makes a new object its owner controls until something says otherwise.
    let spell = matches!(from, ZoneKind::Stack) && matches!(to, ZoneKind::Battlefield);
    s.set_controller(if spell { old.controller() } else { old.owner() });
    s.origin = old.origin;
    s.cmdr = old.cmdr;
    // The attach chain is the slot's, not the object's: an object attached
    // to the old one is still in it, its link stale (CR 704.5m; emit's attach.rs).
    s.attach_head = old.attach_head;
    s.status = old.status & status::CARRIED;
    if s.status != 0 {
        s.base = old.base;
    }
    if matches!(from, ZoneKind::Stack) && matches!(to, ZoneKind::Battlefield) {
        s.cast_x = old.cast_x;
        s.cast_flags = old.cast_flags;
    }
    s
}

impl Parts<'_> {
    /// The store-side `ZoneMove` fold (01, "Algorithms", phase 3; 03's
    /// `ZoneMove` row): checks the arguments, then [`Parts::move_slot`].
    /// `Create` must come from `NONE` and `Cease` go to `NONE`, and only they
    /// may (03, "ZoneMove causes").
    pub fn zone_move(
        &mut self,
        slot: u16,
        from: u8,
        to: u8,
        pos: Pos,
        cause: Cause,
    ) -> Result<ObjRef, MoveError> {
        if (from == NONE) != (cause == Cause::Create) || (to == NONE) != (cause == Cause::Cease) {
            return Err(MoveError::BadCause);
        }
        self.move_slot(slot, from, to, pos)
    }

    /// Moves `slot` from zone `from` to zone `to` at `pos` and makes it a new
    /// object (CR 400.7): removes it from the source segment and inserts it at
    /// the destination, bumps the incarnation, resets transient fields and
    /// keeps physical ones (D20, [`reset_transient`]), frees its counter
    /// spill cells (CR 122.2), clears its bit in every locked set (06: a new
    /// object is never a member, CR 611.2c), stamps a new timestamp (CR
    /// 613.7e) and sets `known` (CR 400.2). A move whose destination is its
    /// current zone changes no segment but still bumps the incarnation (CR
    /// 400.8 to 400.10, D5). From `NONE` the slot must be free and its
    /// physical fields already written; to `NONE` the slot is wiped and freed
    /// (CR 111.7). `Draw` and `PushSpell` fold through here too (D5).
    ///
    /// Not here: the LKI record (01's LKI story), dirty bits and generations
    /// (`derived`, written by `emit`), and the journal (03).
    pub fn move_slot(
        &mut self,
        slot: u16,
        from: u8,
        to: u8,
        pos: Pos,
    ) -> Result<ObjRef, MoveError> {
        let si = slot as usize;
        if si >= self.slots.len() {
            return Err(MoveError::BadSlot);
        }
        if self.slots[si].zone != from {
            return Err(MoveError::NotInZone);
        }
        let hf = header_of(self.index, from);
        let ht = header_of(self.index, to);
        if (from != NONE && hf.is_none()) || (to != NONE && ht.is_none()) {
            return Err(MoveError::BadZone);
        }
        if from == NONE && !bit(self.free, si) {
            return Err(MoveError::NotFree);
        }
        // Segments: unlink from the source, link into the destination; a
        // same-zone move repositions in an ordered zone (01 "Algorithms").
        if from != to || repositions(from, self.n) {
            if let Some(h) = hf {
                // The slot's zone byte names this segment (verify), so it is found.
                let p = position(self.order, self.zones, h, slot).ok_or(MoveError::NotInZone)?;
                remove(self.order, self.zones, h, p);
            }
            if let Some(h) = ht {
                let len = self.zones[h].len as usize;
                let p = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => len,
                    Pos::FromTop(k) => (k as usize).min(len),
                };
                insert(self.order, self.zones, h, p, slot);
            }
        }
        let old = self.slots[si];
        self.free_counter_spill(old.spill);
        let words = self.locked.len() / 16;
        for set in 0..16 {
            set_bit(&mut self.locked[set * words..(set + 1) * words], si, false);
        }
        let (fk, tk) = (kind(from, self.n), kind(to, self.n));
        let mut s = if to == NONE {
            FREE_SLOT
        } else {
            reset_transient(&old, fk, tk)
        };
        s.incarnation = next_incarnation(old.incarnation);
        s.zone = to;
        if to != NONE {
            s.timestamp = *self.next_ts;
            *self.next_ts = self.next_ts.wrapping_add(1);
            s.known = known_after(tk, s.owner(), self.n);
        }
        self.slots[si] = s;
        set_bit(self.free, si, to == NONE);
        // The allocation fold keeps the high-water mark (01 "Slot
        // high-water mark"): a slot leaving `NONE` at or past it raises it.
        if from == NONE && to != NONE && slot >= *self.slot_high {
            *self.slot_high = slot.saturating_add(1);
        }
        Ok(ObjRef {
            slot,
            incarnation: s.incarnation,
        })
    }

    /// Frees a chain of counter spill cells starting at `cell` (CR 122.2).
    fn free_counter_spill(&mut self, mut cell: u16) {
        let mut steps = 0;
        while cell != END
            && (cell as usize) < self.counter_spill.len()
            && steps < self.counter_spill.len()
        {
            let next = self.counter_spill[cell as usize].next;
            self.counter_spill[cell as usize] = FREE_CELL;
            set_bit(self.counter_free, cell as usize, true);
            cell = next;
            steps += 1;
        }
    }

    /// The `Draw` fold (03's `Draw` row): the top card of `seat`'s library
    /// goes to the bottom of its hand as a new object (CR 121.1, 400.7). From
    /// an empty library nothing moves and the seat's drew-from-empty flag is
    /// set (CR 704.5b); the result is then `None`.
    pub fn draw(&mut self, seat: usize) -> Result<Option<ObjRef>, MoveError> {
        if seat >= self.n || seat >= self.seats.len() {
            return Err(MoveError::BadSeat);
        }
        let lib = library(seat);
        let top = segment(self.order, self.zones, self.index, lib)
            .first()
            .copied();
        match top {
            None => {
                self.seats[seat].flags |= DREW_EMPTY;
                Ok(None)
            }
            Some(slot) => self.move_slot(slot, lib, hand(seat), Pos::Bottom).map(Some),
        }
    }

    /// The `PushSpell` fold (03's `PushSpell` row): `slot` goes from its zone
    /// to the top of the stack as a new object (CR 601.2a, 400.7).
    pub fn push_spell(&mut self, slot: u16) -> Result<ObjRef, MoveError> {
        let from = self
            .slots
            .get(slot as usize)
            .ok_or(MoveError::BadSlot)?
            .zone;
        self.move_slot(slot, from, stack(self.n), Pos::Top)
    }
}

// ---------------------------------------------------------------- destinations

/// The position code of [`Pos::Bottom`] in a packed destination.
pub const POS_BOTTOM: u16 = 0xFFFF;

/// A `ZoneMove` row's 24-bit `c`: the destination zone in bits 0 to 7 and
/// the position in bits 8 to 23, the high 16 of the 24 (top 0, `FromTop(k)`
/// k, bottom 0xFFFF; 03, `ZoneMove` "c to zone and position"; F27).
pub const fn pack_dest(to: u8, pos: Pos) -> u32 {
    let p = match pos {
        Pos::Top => 0,
        Pos::Bottom => POS_BOTTOM,
        Pos::FromTop(k) => {
            if k == POS_BOTTOM {
                POS_BOTTOM - 1
            } else {
                k
            }
        }
    };
    to as u32 | (p as u32) << 8
}

/// The destination zone and position of a packed `c` ([`pack_dest`]).
pub const fn unpack_dest(c: u32) -> (u8, Pos) {
    let to = (c & 0xff) as u8;
    let pos = match (c >> 8) as u16 {
        0 => Pos::Top,
        POS_BOTTOM => Pos::Bottom,
        k => Pos::FromTop(k),
    };
    (to, pos)
}

// ---------------------------------------------------------------- zone-move classes

/// A `ZoneMove` event's qualifier (03 "Bucket keys", D5): which class of move
/// it is, so dies, enters, exile and draw listeners never share one bucket.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoneClass {
    /// Any zone to the battlefield, `Create` included.
    Enter = 0,
    /// Battlefield to graveyard (CR 700.4).
    Die = 1,
    /// Battlefield to exile.
    LeaveExile = 2,
    /// Battlefield to hand.
    LeaveHand = 3,
    /// Battlefield to library.
    LeaveLibrary = 4,
    /// Battlefield to the stack or the command zone (not in 03's table).
    LeaveOther = 5,
    /// Cause `Cease`, to zone `NONE` (CR 111.7).
    Cease = 6,
    /// Any other zone to a graveyard: discard, mill, countered.
    ToGraveyard = 7,
    /// Any other zone to exile.
    ToExile = 8,
    /// Any other zone to a hand.
    ToHand = 9,
    /// Any other zone to a library.
    ToLibrary = 10,
    /// To the stack.
    ToStack = 11,
    /// To the command zone (CR 903.9).
    ToCommand = 12,
    /// To or from a reserved zone (15's landings).
    Other = 13,
}

impl ZoneClass {
    /// Classes defined.
    pub const COUNT: usize = 14;
    /// The class with this code, if defined.
    pub const fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Enter,
            1 => Self::Die,
            2 => Self::LeaveExile,
            3 => Self::LeaveHand,
            4 => Self::LeaveLibrary,
            5 => Self::LeaveOther,
            6 => Self::Cease,
            7 => Self::ToGraveyard,
            8 => Self::ToExile,
            9 => Self::ToHand,
            10 => Self::ToLibrary,
            11 => Self::ToStack,
            12 => Self::ToCommand,
            13 => Self::Other,
            _ => return None,
        })
    }
    /// The class's bit in an index's `zq: u16` mask (03 "Bucket keys").
    pub const fn bit(self) -> u16 {
        1 << self as u8
    }
}

/// Zone kinds `ZQ` is indexed by ([`ZoneKind`] as usize).
pub const ZONE_KINDS: usize = 16;
/// Causes `ZQ` is indexed by (a cause set is one u32, 03).
pub const CAUSES: usize = 32;

const fn kind_at(i: usize) -> ZoneKind {
    match i {
        0 => ZoneKind::Library,
        1 => ZoneKind::Hand,
        2 => ZoneKind::Graveyard,
        3 => ZoneKind::Battlefield,
        4 => ZoneKind::Stack,
        5 => ZoneKind::Exile,
        6 => ZoneKind::Command,
        7 => ZoneKind::Ante,
        8 => ZoneKind::SubgameHeld,
        9 => ZoneKind::AttractionDeck,
        10 => ZoneKind::Junkyard,
        11 => ZoneKind::SchemeDeck,
        12 => ZoneKind::PlanarDeck,
        13 => ZoneKind::ContraptionDeck,
        14 => ZoneKind::Scrapheap,
        _ => ZoneKind::None,
    }
}

const fn is_reserved(k: ZoneKind) -> bool {
    !matches!(
        k,
        ZoneKind::Library
            | ZoneKind::Hand
            | ZoneKind::Graveyard
            | ZoneKind::Battlefield
            | ZoneKind::Stack
            | ZoneKind::Exile
            | ZoneKind::Command
            | ZoneKind::None
    )
}

/// The class of a move by `cause` from a `from` zone to a `to` zone (03 "Bucket keys").
pub const fn classify(cause: u8, from: ZoneKind, to: ZoneKind) -> ZoneClass {
    use ZoneKind as K;
    if cause == Cause::Cease as u8 {
        return ZoneClass::Cease;
    }
    if is_reserved(from) || is_reserved(to) {
        return ZoneClass::Other;
    }
    match (from, to) {
        (_, K::Battlefield) => ZoneClass::Enter,
        (K::Battlefield, K::Graveyard) => ZoneClass::Die,
        (K::Battlefield, K::Exile) => ZoneClass::LeaveExile,
        (K::Battlefield, K::Hand) => ZoneClass::LeaveHand,
        (K::Battlefield, K::Library) => ZoneClass::LeaveLibrary,
        (K::Battlefield, _) => ZoneClass::LeaveOther,
        (_, K::Graveyard) => ZoneClass::ToGraveyard,
        (_, K::Exile) => ZoneClass::ToExile,
        (_, K::Hand) => ZoneClass::ToHand,
        (_, K::Library) => ZoneClass::ToLibrary,
        (_, K::Stack) => ZoneClass::ToStack,
        (_, K::Command) => ZoneClass::ToCommand,
        _ => ZoneClass::Other,
    }
}

/// `ZQ[cause][from][to]`: the zone-move class of every (cause, from-kind,
/// to-kind), as a `ZoneClass` code (03 "Bucket keys"). One load per probe.
pub static ZQ: [[[u8; ZONE_KINDS]; ZONE_KINDS]; CAUSES] = {
    let mut t = [[[0u8; ZONE_KINDS]; ZONE_KINDS]; CAUSES];
    let mut c = 0;
    while c < CAUSES {
        let mut f = 0;
        while f < ZONE_KINDS {
            let mut z = 0;
            while z < ZONE_KINDS {
                t[c][f][z] = classify(c as u8, kind_at(f), kind_at(z)) as u8;
                z += 1;
            }
            f += 1;
        }
        c += 1;
    }
    t
};

/// The zone-move class of a move by `cause` from zone number `from` to `to` at `n` seats.
pub fn zone_class(cause: u8, from: u8, to: u8, n: usize) -> ZoneClass {
    let q = ZQ[cause as usize % CAUSES][kind(from, n) as usize][kind(to, n) as usize];
    ZoneClass::from_u8(q).unwrap_or(ZoneClass::Other)
}
