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

use crate::store::d01_store_identity_zones::{CounterCell, SeatFacts, Slot};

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

/// `a[i] = v` in a const body (an index past the end is left alone).
pub(crate) const fn put<T: Copy>(a: &mut [T], i: usize, v: T) {
    if let Some((_, [c, ..])) = a.split_at_mut_checked(i) {
        *c = v;
    }
}

/// `a[i]` in a const body, or `d` past the end.
pub(crate) const fn pick<T: Copy>(a: &[T], i: usize, d: T) -> T {
    match a.split_at_checked(i) {
        Some((_, [x, ..])) => *x,
        _ => d,
    }
}

/// `ZONE_HEADER_IDX` for `n` seats (01, "Records"): zone number to dense
/// header index, `NONE` for an unused number. Numbers 0 to 3N+3 map to
/// themselves, 64 to 68 to 3N+4 to 3N+8, and seat `s` of per-seat block `b`
/// (zone 80 + 16b + s) to 3N+9 + bN + s.
pub const fn header_index(n: usize) -> [u8; 256] {
    let mut t = [NONE; 256];
    let mut z = 0;
    while z < 3 * n + 4 {
        put(&mut t, z, z as u8);
        z += 1;
    }
    let mut r = 0;
    while r < 5 {
        put(&mut t, 64 + r, (3 * n + 4 + r) as u8);
        r += 1;
    }
    let mut b = 0;
    while b < 6 {
        let mut s = 0;
        while s < n {
            put(&mut t, 80 + 16 * b + s, (3 * n + 9 + b * n + s) as u8);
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

pub mod status;

/// Seat `flags` bit 0: drew from an empty library (CR 704.5b, written by `Draw`).
pub const DREW_EMPTY: u8 = 1;

/// Is bit `i` of a bitmap set.
pub const fn bit(words: &[u32], i: usize) -> bool {
    match words.split_at_checked(i / 32) {
        Some((_, [w, ..])) => *w & (1 << (i % 32)) != 0,
        _ => false,
    }
}

/// Sets or clears bit `i` of a bitmap.
pub fn set_bit(words: &mut [u32], i: usize, on: bool) {
    let m = 1u32 << (i % 32);
    if let Some(w) = words.get_mut(i / 32) {
        if on {
            *w |= m;
        } else {
            *w &= !m;
        }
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
    match index.get(z as usize) {
        Some(&h) if h != NONE => Some(h as usize),
        _ => None,
    }
}

/// Whether `s` is in a hand, a library, a graveyard, exile or the command zone and is no card: a
/// copy of a card that waits to be cast, or a token that left the battlefield (CR 108.2, 707.12).
/// It is gone at the next state-based check (CR 704.5d, 704.5e); until then nothing that counts,
/// targets or finds the cards of that zone takes it. The effect that made the copies holds them in
/// a set register and asks nothing here.
#[inline]
pub fn no_card(s: &Slot, n: usize) -> bool {
    s.status & (status::TOKEN | status::COPY) != 0
        && s.zone != battlefield(n)
        && s.zone != stack(n)
        // Engine point (CR 108.2): wrong, a waiting copy is one of the cards there.
        && !crate::mutant::on("waiting-copy-is-a-card")
}

/// Whether `s`, in a game of `n` seats, is a spell or ability that a departed player (`left`, the header's
/// mask) owns or controls (an ability has no owner, CR 113.8). Of those only the one that was resolving still
/// has its slot, for the rest of its text (CR 608.2m): it has ceased to exist (CR 800.4a), so nothing that
/// counts, targets, moves, lists or shows the objects on the stack takes it.
#[inline]
pub fn ceased(s: &Slot, n: usize, left: u8) -> bool {
    let has = |seat: u8| left >> (seat & 7) & 1 != 0;
    s.zone == stack(n)
        && left != 0
        && (has(s.controller()) || s.stack_source == 0 && has(s.owner()))
}

/// The seats that have left the game, of the header's seat fields (13-seat-header `left`).
#[inline]
pub fn left_seats(seat_fields: &[u8; 8]) -> u8 {
    seat_fields[core::mem::offset_of!(crate::store::d13_multiplayer::SeatHeader, left)]
}

/// Zone `z`'s slots, top first (01, "Decisions": iteration is a slice).
#[inline]
pub fn segment<'o>(order: &'o [u16], zones: &[ZoneHeader], index: &[u8; 256], z: u8) -> &'o [u16] {
    let seg = header_of(index, z)
        .and_then(|h| zones.get(h))
        .and_then(|zh| order.get(zh.start as usize..zh.start as usize + zh.len as usize));
    seg.unwrap_or(&[])
}

/// Inserts `slot` into segment `h` at index `p` (clamped to its length),
/// keeping every other entry's order: one `memmove` of the order tail, then
/// each later segment's start moves by one (01, "Algorithms": link).
pub fn insert(order: &mut [u16], zones: &mut [ZoneHeader], h: usize, p: usize, slot: u16) {
    let end = used(zones);
    let Some((head, tail)) = zones.split_at_mut_checked(h + 1) else {
        return;
    };
    let Some(hd) = head.last_mut() else {
        return;
    };
    let p = p.min(hd.len as usize);
    let at = hd.start as usize + p;
    order.copy_within(at..end, at + 1);
    if let Some(o) = order.get_mut(at) {
        *o = slot;
    }
    hd.len += 1;
    for z in tail {
        z.start += 1;
    }
}

/// Removes the entry at index `p` of segment `h`, keeping every other entry's
/// order (01, "Algorithms": unlink). Returns the slot it held (`END` for a
/// segment or index that is not there, and then nothing moves).
pub fn remove(order: &mut [u16], zones: &mut [ZoneHeader], h: usize, p: usize) -> u16 {
    let end = used(zones);
    let Some((head, tail)) = zones.split_at_mut_checked(h + 1) else {
        return END;
    };
    let Some(hd) = head.last_mut() else {
        return END;
    };
    let at = hd.start as usize + p;
    let Some(&slot) = order.get(at) else {
        return END;
    };
    order.copy_within(at + 1..end, at);
    if let Some(last) = order.get_mut(end - 1) {
        *last = END;
    }
    hd.len -= 1;
    for z in tail {
        z.start -= 1;
    }
    slot
}

/// Moves the entry at index `pf` of segment `hf` to index `pt` (clamped to
/// the destination's length after removal) of segment `ht`, in one shift over
/// the span between the two positions and one pass over the headers between
/// `hf` and `ht`. Bit-for-bit identical to [`remove`] followed by [`insert`]
/// when `hf` and `ht` are valid headers and `pf < zones[hf].len`. Returns the
/// moved slot, or `END` if `hf`, `ht`, or `pf` is out of range (and then
/// nothing moves).
pub fn relocate(
    order: &mut [u16],
    zones: &mut [ZoneHeader],
    hf: usize,
    pf: usize,
    ht: usize,
    pt: usize,
) -> u16 {
    let (Some(&zf), Some(&zt)) = (zones.get(hf), zones.get(ht)) else {
        return END;
    };
    if pf >= zf.len as usize {
        return END;
    }
    let at_from = zf.start as usize + pf;
    let Some(&slot) = order.get(at_from) else {
        return END;
    };
    let at_to = if hf == ht {
        zf.start as usize + pt.min(zf.len as usize - 1)
    } else if hf < ht {
        let Some(start_after) = (zt.start as usize).checked_sub(1) else {
            return END;
        };
        start_after + pt.min(zt.len as usize)
    } else {
        zt.start as usize + pt.min(zt.len as usize)
    };
    if at_to >= order.len() {
        return END;
    }
    if at_from < at_to {
        order.copy_within(at_from + 1..at_to + 1, at_from);
        if let Some(o) = order.get_mut(at_to) {
            *o = slot;
        }
    } else if at_to < at_from {
        order.copy_within(at_to..at_from, at_to + 1);
        if let Some(o) = order.get_mut(at_to) {
            *o = slot;
        }
    }
    shift_headers(zones, hf, ht);
    slot
}

/// Updates the zone headers in `hf..=ht` (or `ht..=hf`) for [`relocate`].
#[inline]
fn shift_headers(zones: &mut [ZoneHeader], hf: usize, ht: usize) {
    if hf < ht {
        if let Some(mid) = zones.get_mut(hf..=ht)
            && let Some((first, rest)) = mid.split_first_mut()
        {
            first.len -= 1;
            for z in rest.iter_mut() {
                z.start -= 1;
            }
            if let Some(last) = rest.last_mut() {
                last.len += 1;
            }
        }
    } else if hf > ht
        && let Some(mid) = zones.get_mut(ht..=hf)
        && let Some((first, rest)) = mid.split_first_mut()
    {
        first.len += 1;
        for z in rest.iter_mut() {
            z.start += 1;
        }
        if let Some(last) = rest.last_mut() {
            last.len -= 1;
        }
    }
}

/// The index of `slot` within segment `h`.
pub fn position(order: &[u16], zones: &[ZoneHeader], h: usize, slot: u16) -> Option<usize> {
    let zh = zones.get(h)?;
    let s = zh.start as usize;
    order
        .get(s..s + zh.len as usize)?
        .iter()
        .position(|&x| x == slot)
}

/// The incarnation of every library and hand card a seat's copy hides (12
/// "Redact"): one that no object of a game reaches, so that a reference to an
/// object that is gone names no hidden card (CR 400.7). Not `u16::MAX`, which a
/// shuffle refuses as a wrap.
pub const HIDDEN_INCARNATION: u16 = 0x7000;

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

/// The `k`-th card a run of draws takes from library segment `lib`: from its
/// top (CR 121.1).
#[inline]
pub fn drawn(lib: &[u16], k: usize) -> Option<u16> {
    // Engine point (CR 121.1): wrong, a draw takes the bottom card.
    if crate::mutant::on("draw-takes-bottom-card") {
        return lib
            .len()
            .checked_sub(k + 1)
            .and_then(|i| lib.get(i))
            .copied();
    }
    lib.get(k).copied()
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

/// `(1 << seat)` widened with `seat`'s controller when `ctl_by != 0`
/// (CR 724.4). The common case (`ctl_by == 0`) is one byte load and one
/// branch; the widening itself is out of line.
#[inline]
pub fn widen_seat(seat: u8, facts: &[SeatFacts]) -> u8 {
    let mask = (1u32 << seat) as u8;
    let ctl = facts.get(seat as usize).map_or(0, |f| f.ctl_by);
    if ctl == 0 { mask } else { widen_ctl(mask, ctl) }
}

#[cold]
#[inline(never)]
fn widen_ctl(mask: u8, ctl: u8) -> u8 {
    let c = ctl - 1;
    if c < 8 { mask | (1 << c) } else { mask }
}

/// [`known_after`] widened for a controlled seat (CR 724.4). Public zones are
/// already known to every seat and non-hand hidden zones to none, so only
/// `ZoneKind::Hand` reads `facts` (one `ctl_by` byte).
#[inline]
pub fn known_after_widened(to: ZoneKind, owner: u8, n: usize, facts: &[SeatFacts]) -> u8 {
    // Engine point (CR 400.2): wrong, every zone is public.
    if to.is_public() || crate::mutant::on("every-zone-public") {
        ((1u32 << n) - 1) as u8
    } else if matches!(to, ZoneKind::Hand) {
        widen_seat(owner, facts)
    } else {
        0
    }
}

/// Engine point (CR 400.2): wrong, a card that everyone saw go to a hand is known there to its owner alone.
pub(crate) fn lost_in_hand() -> bool {
    crate::mutant::on("returned-card-lost-in-hand")
}

/// Engine point (CR 402.3): wrong, the rest of a hand stays known as a card nobody saw leaves it, so the card that
/// left is known by what is missing.
pub fn hand_stays_known() -> bool {
    crate::mutant::on("hand-known-after-an-unseen-card-left")
}

/// [`known_after_widened`] of a card the seats `known` knew in a zone of kind `from`, once it is in the hand of
/// `owner`: a hand it goes to from a public zone does not make anyone forget it (CR 400.2). A permanent or a spell
/// is shown as it leaves (708.9); a card exiled face down is known to who saw it there. What a library gives up out
/// of sight is known to its owner alone; a drawn card is its top card, which `fold_draw` carries over.
pub fn known_in_hand(known: u8, from: ZoneKind, owner: u8, n: usize, facts: &[SeatFacts]) -> u8 {
    let base = known_after_widened(ZoneKind::Hand, owner, n, facts);
    if lost_in_hand() {
        return base;
    }
    match from {
        ZoneKind::Battlefield | ZoneKind::Stack => ((1u32 << n) - 1) as u8,
        ZoneKind::Library | ZoneKind::Hand | ZoneKind::None => base,
        _ => base | known,
    }
}

/// The seats that know a card of seat `owner`, which the seats `known` knew in zone `from`, once it is put
/// into a library (CR 400.2): whoever sees the card and the place it goes to knows it there, until the
/// library is shuffled (CR 701.24a). So a card from a public zone stays known to who saw its face, to every
/// seat when a permanent or a spell is shown as it leaves (CR 708.9), and a card from a hand to its owner.
/// What moves inside a library is known to nobody by the move alone: whoever picks it out of sight says who
/// saw it. When every player sees which card is moved (`shown`: the top card, one named out of a revealed
/// hand), who knew it still does, wherever it was (CR 401.2, 701.20a).
pub fn known_in_library(
    (known, owner): (u8, u8),
    (from, shown): (u8, bool),
    n: usize,
    facts: &[SeatFacts],
) -> u8 {
    // Engine point `public-card-lost-in-library` (CR 400.2): wrong, nobody knows a card once it is in a library.
    if crate::mutant::on("public-card-lost-in-library") {
        return 0;
    }
    // Engine points (CR 401.2): wrong, a card that all saw moved is lost to who knew it; and a card its owner
    // picks out of sight is followed by who knew it.
    let shown = (shown && !crate::mutant::on("shown-card-lost-in-library"))
        || crate::mutant::on("unseen-pick-followed-into-library");
    match kind(from, n) {
        ZoneKind::Battlefield | ZoneKind::Stack => ((1u32 << n) - 1) as u8,
        ZoneKind::Hand if shown => known | widen_seat(owner, facts),
        ZoneKind::Library if shown => known,
        ZoneKind::Hand => widen_seat(owner, facts),
        ZoneKind::Library | ZoneKind::None => 0,
        _ => known,
    }
}

/// `known` with the controller of every seat in it added (CR 724.4: a
/// player who controls another player's turn may see what that player may
/// see). `ctl_by` is the seat facts' `ctl_by` byte, seat + 1, 0 none; with no
/// controller the mask is returned as it came.
#[inline]
pub fn widen_known(known: u8, facts: &[SeatFacts]) -> u8 {
    let all = ((1u32 << facts.len().min(8)) - 1) as u8;
    if known == 0 || known == all {
        return known;
    }
    if known.is_power_of_two() {
        let s = known.trailing_zeros() as usize;
        let ctl = facts.get(s).map_or(0, |f| f.ctl_by);
        return if ctl == 0 {
            known
        } else {
            widen_ctl(known, ctl)
        };
    }
    widen_known_many(known, facts)
}

#[cold]
#[inline(never)]
fn widen_known_many(known: u8, facts: &[SeatFacts]) -> u8 {
    let mut out = known;
    let mut rest = known;
    while rest != 0 {
        let s = rest.trailing_zeros() as usize;
        rest &= rest - 1;
        if let Some(c) = facts.get(s).and_then(|f| f.ctl_by.checked_sub(1))
            && c < 8
        {
            out |= 1 << c;
        }
    }
    out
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

/// The player that a move onto the battlefield, with destination `c`, names over every other rule of who
/// controls what enters (CR 110.2, 616.1b), written by [`with_under`] where the position would be: a
/// permanent has none, and [`POS_BOTTOM`] or a place in a library names nobody.
pub const fn under(c: u32) -> Option<u8> {
    match (c >> 8) & 0xFFFF {
        p @ 1..=8 => Some((p - 1) as u8),
        _ => None,
    }
}

/// The destination `c`, the battlefield, with `seat` as the player it enters under ([`under`]).
pub const fn with_under(c: u32, seat: u8) -> u32 {
    c & 0xff | (seat as u32 + 1) << 8
}

mod class;
mod fold;
pub use class::{CAUSES, ZONE_KINDS, ZQ, ZoneClass, classify, zone_class};
pub use fold::{Parts, reset_transient};
