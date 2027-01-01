//! The facet-to-field map: which store facet (D12) owns each store field, and
//! [`StoreFacets::touched`], the facets whose bytes differ between two stores.
//! 03 "Invariants and verify": every fold writes only `WRITES[kind]`; a test
//! or a `verify` caller compares a store before and after a fold and checks
//! `touched & !WRITES[kind] == 0`. The mark buffer is the journal itself and
//! belongs to no facet. A change in a field no facet owns (a reserve byte, an
//! undefined status bit) reports [`facet::ALL`], so it fails every check.

use super::facet::{self, FacetSet};
use super::tally;
use crate::facts::{MARK_SRC, TURN_HISTORY};
use crate::store::d01_store_identity_zones::{Header, Seat, SeatFacts, Slot};
use crate::store::d04_control_stack::Control;
use crate::store::d06_layers::CeRecord;
use crate::zone::{self, status};

/// The facet of each slot status bit (01 "Records"); undefined bits own nothing.
const STATUS_FACETS: [FacetSet; 16] = [
    facet::TAPPED,
    facet::CHARS_BASE,
    facet::FACE_DOWN,
    facet::PHASING,
    facet::CHARS_BASE,
    facet::CHARS_BASE,
    facet::CONTROL_SINCE,
    facet::CHARS_BASE,
    facet::COMBAT,
    facet::COMBAT,
    facet::KNOWN,
    facet::PILE,
    facet::DEATHTOUCHED,
    facet::STICKERS,
    facet::ALL,
    facet::ALL,
];

const _: () = assert!(status::DEATHTOUCHED == 1 << 12 && status::PILE_DOWN == 1 << 11);

/// Facets of a status change from `a` to `b`.
///
/// One step per bit that flipped, not the 16-bit scan it replaced: a rollback
/// restores a status word one fold wrote, so one or two bits differ, and this
/// runs per restored record on the undo path (03 "Undo marks", D6).
pub const fn status_facets(a: u16, b: u16) -> FacetSet {
    let mut d = a ^ b;
    let mut f = 0;
    while d != 0 {
        if let Some((_, [fs, ..])) = STATUS_FACETS.split_at_checked(d.trailing_zeros() as usize) {
            f |= *fs;
        }
        d &= d - 1;
    }
    f
}

/// Slot byte ranges and their facets (slot.toml), for rollback's set-dirty.
const SLOT_RANGES: [(usize, usize, FacetSet); 22] = [
    (0, 2, facet::INCARNATION),
    (2, 5, facet::CHARS_BASE),
    (5, 6, facet::ZONE),
    (6, 7, facet::OWNER | facet::CONTROLLER),
    (7, 8, facet::KNOWN),
    (
        8,
        10,
        facet::TAPPED
            | facet::CHARS_BASE
            | facet::FACE_DOWN
            | facet::PHASING
            | facet::CONTROL_SINCE
            | facet::COMBAT
            | facet::KNOWN
            | facet::PILE
            | facet::DEATHTOUCHED,
    ),
    (10, 12, facet::DAMAGE),
    (12, 16, facet::TIMESTAMP),
    (16, 20, facet::ATTACH),
    (20, 24, facet::STACK),
    (24, 36, facet::COUNTERS),
    (36, 38, facet::COUNTERS),
    (38, 48, facet::STACK),
    (48, 50, facet::PILE),
    (50, 51, facet::CHARS_BASE),
    (51, 52, facet::FACE_DOWN),
    (52, 56, facet::CHARS_BASE),
    (56, 58, facet::CHARS_BASE),
    // `cmdr`, the physical commander marker (13 "Commander marker"; its
    // read-set row names `DESIGNATION`), so `Designate` stays in its set.
    (58, 59, facet::DESIGNATION),
    // `ctl_base`: low nibble is the controller layer 2 starts from
    // (ControlChange, CONTROLLER); high nibble holds permanent state
    // designations (Class level, CR 717.2b; SetFace, CHARS_BASE).
    (59, 60, facet::CONTROLLER | facet::CHARS_BASE),
    (60, 64, facet::ATTACH),
    (64, 64, 0),
];

/// Compile-time per-byte facet table `(facets, run_len, all)` derived from a
/// slice of `(start, end, facet)` ranges: `facets[b]` is the union of facets
/// covering byte `b`, and `run_len[b]` is the number of consecutive bytes from
/// `b` sharing `facets[b]`, so single-field restores finish in one lookup and
/// multi-field restores step by field rather than scanning every range.
const fn build_range_lut<const N: usize>(
    mut ranges: &[(usize, usize, FacetSet)],
) -> ([FacetSet; N], [u8; N], FacetSet) {
    let mut facets = [0u64; N];
    let mut run = [1u8; N];
    let mut all = 0u64;
    while let [(s, e, fs), rest @ ..] = ranges {
        let mut b = *s;
        while b < *e && b < N {
            let cur = zone::pick(&facets, b, 0);
            zone::put(&mut facets, b, cur | *fs);
            all |= *fs;
            b += 1;
        }
        ranges = rest;
    }
    let mut b = N;
    while b > 1 {
        b -= 1;
        if zone::pick(&facets, b - 1, 0) == zone::pick(&facets, b, 0) {
            let next = zone::pick(&run, b, 1);
            zone::put(&mut run, b - 1, next.saturating_add(1));
        }
    }
    (facets, run, all)
}

#[inline(always)]
fn range_facets_lut<const N: usize>(
    lut: &([FacetSet; N], [u8; N], FacetSet),
    off: usize,
    len: usize,
) -> FacetSet {
    if len == 0 || off >= N {
        return 0;
    }
    let end = off.saturating_add(len).min(N);
    if off == 0 && end == N {
        return lut.2;
    }
    let mut f = 0;
    let mut cur = off;
    while cur < end {
        let Some(&fs) = lut.0.get(cur) else { break };
        let Some(&step) = lut.1.get(cur) else { break };
        f |= fs;
        cur += usize::from(step);
    }
    f
}

const SLOT_LUT: ([FacetSet; 64], [u8; 64], FacetSet) = build_range_lut(&SLOT_RANGES);

/// Facets owning any byte of slot bytes `off..off + len`.
#[inline]
pub fn slot_range_facets(off: usize, len: usize) -> FacetSet {
    range_facets_lut(&SLOT_LUT, off, len)
}

/// Seat byte ranges and their facets (01-seat.toml).
const SEAT_RANGES: [(usize, usize, FacetSet); 14] = [
    (0, 64, facet::POOL),
    // The commander part (13-seat-cmdr): cards, then `cmd_casts` (the
    // tax count `CastCommitted` writes, `CAST_TALLY`), identity and flags,
    // then the departure turn and step (`SeatLeaves`, `SEAT_STATUS`).
    (64, 68, facet::DESIGNATION),
    (68, 70, facet::CAST_TALLY),
    // Identity, then `cmdr_flags`, whose pending-return bits only `sba_cand`
    // reads (`SEAT_MARKS`): one range, so a restore dirties both.
    (70, 72, facet::DESIGNATION | facet::SEAT_MARKS),
    (72, 75, facet::SEAT_STATUS),
    (75, 76, 0),
    (76, 80, facet::LIFE),
    (80, 86, facet::SEAT_COUNTERS),
    (86, 88, facet::DESIGNATION),
    // The seat `flags` byte: the drew-from-empty flag (`SEAT_MARKS`).
    (88, 89, facet::SEAT_MARKS),
    (89, 94, facet::TEAM),
    // `lands_played` (CR 305.2): a this-turn count.
    (94, 95, facet::TALLY),
    // `adventures` (CR 716.3d): a count kept with the cards it counts.
    (95, 96, facet::DESIGNATION),
    (96, 96, 0),
];

const SEAT_LUT: ([FacetSet; 96], [u8; 96], FacetSet) = build_range_lut(&SEAT_RANGES);

/// Facets owning any byte of seat bytes `off..off + len`.
#[inline]
pub fn seat_range_facets(off: usize, len: usize) -> FacetSet {
    range_facets_lut(&SEAT_LUT, off, len)
}

/// Header byte ranges and their facets (01-header.toml, 13-seat-header.toml).
const HEADER_RANGES: [(usize, usize, FacetSet); 17] = [
    (0, 4, facet::TURN | facet::CONTROL),
    (4, 5, facet::SEAT_STATUS),
    (5, 6, facet::GAME),
    (6, 7, facet::GAME),
    (7, 8, facet::SEAT_STATUS | facet::GAME),
    (8, 40, facet::RNG),
    (40, 44, facet::TIMESTAMP),
    (44, 46, facet::CONTROL),
    (46, 48, facet::TALLY),
    (48, 49, facet::DESIGNATION),
    (49, 50, facet::TEAM),
    (50, 51, facet::TURN),
    (51, 52, facet::NEST),
    (52, 56, facet::MARKERS),
    (56, 58, facet::ZONE),
    (58, 62, facet::CE),
    (62, 64, facet::DEATHTOUCHED),
];

// The ranges tile the header from byte 0 to its end, in order, so
// no restorable byte is left without a facet (01 "store header").
const _: () = assert!(tiles(&HEADER_RANGES, super::emit::header_at::END));

const HEADER_LUT: (
    [FacetSet; super::emit::header_at::END],
    [u8; super::emit::header_at::END],
    FacetSet,
) = build_range_lut(&HEADER_RANGES);

/// Facets owning any byte of header bytes `off..off + len` (01-header.toml,
/// 13-seat-header.toml): every byte up to the reserve, so a restored header
/// byte always sets its facet dirty. Byte 5 is `winners` and bit 1 of byte 7
/// `game_over` (GAME, CR 104.2); byte 6 is `format`, `GameSetup`'s (GAME);
/// bytes 56 and 57 are `slot_high`, written only by the allocating move
/// (ZONE; 01 "Slot high-water mark").
#[inline]
pub fn header_range_facets(off: usize, len: usize) -> FacetSet {
    range_facets_lut(&HEADER_LUT, off, len)
}

#[cfg(test)]
mod lut_tests {
    use super::*;

    fn scan(ranges: &[(usize, usize, FacetSet)], off: usize, len: usize) -> FacetSet {
        let end = off + len;
        ranges
            .iter()
            .filter(|(s, e, _)| *s < end && off < *e)
            .fold(0, |f, (_, _, x)| f | x)
    }

    #[test]
    fn range_facet_luts_match_reference_scan_exhaustively() {
        for off in 0..=64 {
            assert_eq!(slot_range_facets(off, 0), 0);
            assert_eq!(header_range_facets(off, 0), 0);
            for len in 1..=64 - off {
                assert_eq!(
                    slot_range_facets(off, len),
                    scan(&SLOT_RANGES, off, len),
                    "slot {off}+{len}"
                );
                assert_eq!(
                    header_range_facets(off, len),
                    scan(&HEADER_RANGES, off, len),
                    "header {off}+{len}"
                );
            }
        }
        for off in 0..=96 {
            assert_eq!(seat_range_facets(off, 0), 0);
            for len in 1..=96 - off {
                assert_eq!(
                    seat_range_facets(off, len),
                    scan(&SEAT_RANGES, off, len),
                    "seat {off}+{len}"
                );
            }
        }
    }
}

/// Whether `r` covers bytes `0..end` in order, each range non-empty and
/// owned by some facet (a compile-time check of [`header_range_facets`]).
const fn tiles(mut r: &[(usize, usize, FacetSet)], end: usize) -> bool {
    let mut at = 0;
    while let [(s, e, f), rest @ ..] = r {
        if *s != at || *e <= at || *f == 0 {
            return false;
        }
        at = *e;
        r = rest;
    }
    at == end
}

/// Facets whose fields differ between two slot records. Writing a free slot
/// (`Create`) or wiping one (`Cease`) is the zone change itself: the slot's
/// identity there counts as `ZONE`, not `OWNER` (01, `Store::create`).
pub fn slot_facets(a: &Slot, b: &Slot) -> FacetSet {
    let diff = [
        (a.incarnation != b.incarnation, facet::INCARNATION),
        (a.card != b.card || a.face != b.face, facet::CHARS_BASE),
        (a.zone != b.zone, facet::ZONE),
        (a.owner() != b.owner(), facet::OWNER),
        (a.controller() != b.controller(), facet::CONTROLLER),
        (a.known != b.known, facet::KNOWN),
        (a.damage != b.damage, facet::DAMAGE),
        (a.timestamp != b.timestamp, facet::TIMESTAMP),
        (
            a.attached != b.attached
                || a.attach_head != b.attach_head
                || a.attach_next != b.attach_next,
            facet::ATTACH,
        ),
        (
            a.counters_0 != b.counters_0
                || a.counters_1 != b.counters_1
                || a.counters_2 != b.counters_2
                || a.spill != b.spill,
            facet::COUNTERS,
        ),
        (
            a.stack_source != b.stack_source
                || a.cast_x != b.cast_x
                || a.cast_flags != b.cast_flags
                || a.stack_ability != b.stack_ability
                || a.targets_at != b.targets_at
                || a.choice_at != b.choice_at,
            facet::STACK,
        ),
        (a.pile != b.pile, facet::PILE),
        (
            a.cast_as != b.cast_as || a.base != b.base || a.origin != b.origin,
            facet::CHARS_BASE,
        ),
        (a.cmdr != b.cmdr, facet::DESIGNATION),
        (a.down != b.down, facet::FACE_DOWN),
        (a.ctl_base & 0x0F != b.ctl_base & 0x0F, facet::CONTROLLER),
        (a.ctl_base & 0xF0 != b.ctl_base & 0xF0, facet::CHARS_BASE),
    ];
    let f = diff
        .iter()
        .fold(status_facets(a.status, b.status), |f, &(d, x)| {
            f | if d { x } else { 0 }
        });
    if (a.zone == zone::NONE || b.zone == zone::NONE) && f != 0 {
        (f & !facet::OWNER) | facet::ZONE
    } else {
        f
    }
}

/// The facets by which two seat facts records differ: `SEAT_COUNTERS` for the kinds
/// of counter among them (CR 122.1), `DESIGNATION` for everything else.
fn seat_fact_facets(x: &SeatFacts, y: &SeatFacts) -> FacetSet {
    let mut f = 0;
    if x.experience != y.experience || x.tickets != y.tickets {
        f |= facet::SEAT_COUNTERS;
    }
    let same = SeatFacts {
        experience: x.experience,
        tickets: x.tickets,
        ..*y
    };
    if *x != same {
        f |= facet::DESIGNATION;
    }
    f
}

/// Facets whose fields differ between two seat records.
pub fn seat_facets(a: &Seat, b: &Seat) -> FacetSet {
    let (x, y) = (
        super::bytes::seat_to_bytes(a),
        super::bytes::seat_to_bytes(b),
    );
    let mut f = 0;
    for (s, e, fs) in SEAT_RANGES {
        if x.get(s..e) != y.get(s..e) {
            f |= if fs == 0 { facet::ALL } else { fs };
        }
    }
    f
}

/// Bit of the seat header's `flags` byte that says the game is over
/// (13-seat-header.toml; set by `GameOver`, cleared by `Restart`).
pub const GAME_OVER: u8 = 1 << 1;

/// Bit of the seat header's `flags` byte that says the engine pays costs
/// itself (13-seat-header.toml; 05 "Automatic payment"): a game option,
/// written once by `GameSetup` (GAME facet).
pub const AUTOPAY: u8 = 1 << 2;

/// Bit of the seat header's `flags` byte that says a split departure's
/// tail is owed (13-seat-header.toml; CR 800.4a): set by `TailOwed` 1 in
/// the departure's first batch, cleared by `TailOwed` 0 in its last
/// (`SEAT_STATUS`).
pub const TAIL_OWED: u8 = 1 << 3;

/// Facets whose fields differ between two store headers.
pub fn header_facets(a: &Header, b: &Header) -> FacetSet {
    let mut f = 0;
    let (sa, sb) = (a.seat_fields, b.seat_fields);
    if sa[0..4] != sb[0..4] {
        f |= facet::TURN | facet::CONTROL;
    }
    if sa[4] != sb[4] || (sa[7] ^ sb[7]) & !(GAME_OVER | AUTOPAY) != 0 {
        f |= facet::SEAT_STATUS;
    }
    // `winners`, the `game_over` flag (13-seat-header.toml; CR 104.2) and
    // the `autopay` option, `GameSetup`'s (GAME).
    if sa[5] != sb[5] || (sa[7] ^ sb[7]) & (GAME_OVER | AUTOPAY) != 0 {
        f |= facet::GAME;
    }
    // `format`: written once, by `GameSetup` (CR 103.1), whose write-set is
    // `GAME` (events.toml); no live kind may write `facet::ALL`, which holds
    // the reserved facets (event_catalogue), so `GAME` owns the byte.
    if sa[6] != sb[6] {
        f |= facet::GAME;
    }
    if a.rng != b.rng {
        f |= facet::RNG;
    }
    if a.next_ts != b.next_ts {
        f |= facet::TIMESTAMP;
    }
    if a.batch_next != b.batch_next {
        f |= facet::CONTROL;
    }
    if a.spells_prev_active != b.spells_prev_active || a.spells_prev_max != b.spells_prev_max {
        f |= facet::TALLY;
    }
    f | header_tail_facets(a, b)
}

/// [`header_facets`] from byte 48 on: day and night to the reserve.
fn header_tail_facets(a: &Header, b: &Header) -> FacetSet {
    let mut f = 0;
    if a.day_night != b.day_night {
        f |= facet::DESIGNATION;
    }
    if a.options != b.options {
        f |= facet::TEAM;
    }
    if a.planar_ctl != b.planar_ctl {
        f |= facet::TURN;
    }
    if a.nest_depth != b.nest_depth {
        f |= facet::NEST;
    }
    let (ma, mb, da, db) = (a.markers, b.markers, a.marker_drop, b.marker_drop);
    if ma != mb || da != db {
        f |= facet::MARKERS;
    }
    // `slot_high` (01 "Slot high-water mark"): the allocating move's.
    let (ha, hb) = (a.slot_high, b.slot_high);
    if ha != hb {
        f |= facet::ZONE;
    }
    // `ce_clock`, `ce_watch` (06 "Durations"): the `CeAdd` and `CeEnd` folds'.
    let (ca, cb, wa, wb) = (a.ce_clock, b.ce_clock, a.ce_watch, b.ce_watch);
    if ca != cb || wa != wb {
        f |= facet::CE;
    }
    // `damaged` (CR 514.2, 702.2b): every fold that changes it writes
    // `DEATHTOUCHED` (`MarkDamage`, `ClearDamage`, `DeathtouchSeen`, a move).
    let (da, db) = (a.damaged, b.damaged);
    if da != db {
        f |= facet::DEATHTOUCHED;
    }
    f
}

/// Facets of a change in this-turn tally `id` ([`tally`]).
pub const fn tally_facet(id: usize) -> FacetSet {
    tally::facet_of(id)
}

/// The facets whose store bytes differ between two stores of one layout.
pub trait StoreFacets {
    /// Every facet owning a field that differs; the mark buffer is ignored.
    fn touched(&self, other: &Self) -> FacetSet;
}

macro_rules! cmp {
    ($f:ident, $a:ident, $b:ident, $facet:expr, $($field:ident),+) => {
        $( {
            let (x, y) = ($a.$field, $b.$field);
            if x != y {
                $f |= $facet;
            }
        } )+
    };
}

macro_rules! touched {
    ($m:ident) => {
        impl StoreFacets for crate::store::$m::Store {
            fn touched(&self, b: &Self) -> FacetSet {
                let a = self;
                let mut f = 0;
                f |= header_facets(&{ a.header }, &{ b.header });
                for (x, y) in a.seats.iter().zip(b.seats.iter()) {
                    f |= seat_facets(x, y);
                }
                for (x, y) in a.slots.iter().zip(b.slots.iter()) {
                    f |= slot_facets(x, y);
                }
                for (x, y) in a.history.iter().zip(b.history.iter()) {
                    for (id, (p, q)) in x.iter().zip(y.iter()).enumerate() {
                        if p != q {
                            f |= tally_facet(id);
                        }
                    }
                }
                if a.facts
                    .iter()
                    .zip(b.facts.iter())
                    // The history flags are no write-set's (`emit::history`; CR 611.3a re-walk in gx-view `ce`).
                    .any(|(x, y)| (x ^ y) & !(MARK_SRC.mask() | TURN_HISTORY.mask()) != 0)
                {
                    f |= facet::DESIGNATION;
                }
                for (x, y) in a.seat_facts.iter().zip(b.seat_facts.iter()) {
                    f |= seat_fact_facets(x, y);
                }
                cmp!(f, a, b, facet::CMDR_DAMAGE, cmd_damage);
                cmp!(f, a, b, facet::ZONE, free);
                cmp!(f, a, b, facet::ORDER, order, zones);
                cmp!(
                    f,
                    a,
                    b,
                    facet::LKI,
                    lki,
                    lki_free,
                    lki_spill_pool,
                    lki_spill
                );
                cmp!(f, a, b, facet::CONTROL, control, frames);
                cmp!(f, a, b, facet::TURN_PLAN, turn_plan);
                cmp!(
                    f,
                    a,
                    b,
                    facet::PENDING,
                    pending,
                    pending_free,
                    trig_records,
                    trig_free
                );
                cmp!(f, a, b, facet::DELAYED, delayed, delayed_free);
                cmp!(f, a, b, facet::SHIELDS, shields, shields_free);
                cmp!(f, a, b, facet::CE, ce, ce_free, locked, locked_free);
                cmp!(f, a, b, facet::COMBAT, combat, combatants, block_pairs);
                cmp!(
                    f,
                    a,
                    b,
                    facet::STACK,
                    targets,
                    targets_free,
                    choices,
                    choices_free
                );
                cmp!(f, a, b, facet::COUNTERS, counter_spill, counter_free);
                cmp!(f, a, b, facet::LINK, links, links_free);
                cmp!(f, a, b, facet::CHARS_BASE, patches, patches_free);
                cmp!(f, a, b, facet::PILE, piles, piles_free);
                cmp!(f, a, b, facet::STICKERS, stickers, stickers_free);
                f
            }
        }
    };
}

touched!(n2);
touched!(n4);
touched!(n8);

/// The live `ce` records of each class, recounted from the records: (end
/// only at a named point, tested at every check), as the header's
/// `ce_clock` and `ce_watch` hold them (06 "Durations", `dur::is_clock`).
pub fn ce_live(ce: &[CeRecord], free: &[u32]) -> (u16, u16) {
    let mut n = (0u16, 0u16);
    for (k, r) in ce.iter().enumerate() {
        if free.get(k / 32).is_some_and(|w| w & 1 << (k % 32) != 0) {
            continue;
        }
        if super::emit::dur::is_clock(r.dur_kind) {
            n.0 = n.0.wrapping_add(1);
        } else {
            n.1 = n.1.wrapping_add(1);
        }
    }
    n
}

/// The header's live-duration counts against a recount of the records.
pub trait CeCounts {
    /// `Ok` when `ce_clock` and `ce_watch` equal [`ce_live`] of the records;
    /// otherwise the recount.
    fn ce_counts(&self) -> Result<(), (u16, u16)>;
    /// Sets the two counts to the recount: for a writer outside `emit` (a
    /// blob decode, a test's deliberately wrong engine), never a fold.
    fn recount_ce(&mut self);
}

macro_rules! ce_counts {
    ($m:ident) => {
        impl CeCounts for crate::store::$m::Store {
            fn ce_counts(&self) -> Result<(), (u16, u16)> {
                let n = ce_live(&self.ce, &self.ce_free);
                let h = (self.header.ce_clock, self.header.ce_watch);
                if n == h { Ok(()) } else { Err(n) }
            }
            fn recount_ce(&mut self) {
                (self.header.ce_clock, self.header.ce_watch) = ce_live(&self.ce, &self.ce_free);
            }
        }
    };
}

ce_counts!(n2);
ce_counts!(n4);
ce_counts!(n8);

/// Whether slot `s` counts in the header's `damaged` at `n` seats: a
/// permanent with marked damage or the deathtouch mark, exactly what
/// cleanup's battlefield walk clears (CR 514.2, 702.2b). Every move makes a
/// new object with neither (CR 400.7), so only the damage folds and a move
/// off the battlefield change it.
pub const fn is_damaged(s: &Slot, n: usize) -> bool {
    s.zone == zone::battlefield(n) && (s.damage != 0 || s.status & status::DEATHTOUCHED != 0)
}

/// The slots [`is_damaged`] holds for, recounted.
pub fn damaged_of(slots: &[Slot], n: usize) -> u16 {
    slots
        .iter()
        .filter(|s| is_damaged(s, n))
        .fold(0u16, |k, _| k.wrapping_add(1))
}

/// The header's damaged-permanent count against a recount of the slots.
pub trait Damaged {
    /// `Ok` when `damaged` equals [`damaged_of`] the slots; otherwise the
    /// recount.
    fn damaged(&self) -> Result<(), u16>;
    /// Sets the count to the recount: for a writer outside `emit` (a blob
    /// decode, a test's deliberately wrong engine), never a fold.
    fn recount_damaged(&mut self);
}

macro_rules! damaged {
    ($m:ident) => {
        impl Damaged for crate::store::$m::Store {
            fn damaged(&self) -> Result<(), u16> {
                let n = damaged_of(&self.slots, crate::store::$m::N);
                if n == self.header.damaged {
                    Ok(())
                } else {
                    Err(n)
                }
            }
            fn recount_damaged(&mut self) {
                self.header.damaged = damaged_of(&self.slots, crate::store::$m::N);
            }
        }
    };
}

damaged!(n2);
damaged!(n4);
damaged!(n8);

/// Why the store's patch pool breaks 11's invariant ("a patch's refs equals
/// the count of its holders (LKI records included) found by a scan", and free
/// patches are zero).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PatchError {
    /// A free patch row is not all zero (`id` is 1-based).
    FreeNotZero(u8),
    /// A holder names a patch id that is out of range or free (`id` is 1-based).
    Dangling(u8),
    /// A live patch's `refs` differs from its counted holders (`id` is 1-based).
    RefMismatch {
        /// 1-based patch id.
        id: u8,
        /// `Patch::refs` stored in the pool.
        stored: u8,
        /// Holders found by scanning CE records, slot bases, LKI rows, the target images of the frames and children.
        counted: u16,
    },
}

/// Scans every patch holder (`ce`, `slots`, `lki`, the frames' target images, child `patches`) and verifies
/// 11's patch-lifetime invariant: every live patch's `refs` equals its holder
/// count, every holder names a live patch, and every free patch row is zero.
pub fn check_patches(
    slots: &[Slot],
    ce: &[CeRecord],
    ce_free: &[u32],
    lki: &[crate::store::d01_store_identity_zones::Lki],
    lki_free: &[u32],
    (patches, patches_free): (&[crate::store::d11_copy_faces::Patch], &[u32]),
    (frames, control): (&[u8], &Control),
) -> Result<(), PatchError> {
    let is_free =
        |words: &[u32], i: usize| words.get(i / 32).is_none_or(|w| w & (1 << (i % 32)) != 0);
    let mut counts = [0u16; 80];
    let mut bump = |id: u8| -> Result<(), PatchError> {
        if id == 0 {
            return Ok(());
        }
        let row = usize::from(id - 1);
        if row >= patches.len() || is_free(patches_free, row) {
            return Err(PatchError::Dangling(id));
        }
        if let Some(c) = counts.get_mut(row) {
            *c = c.saturating_add(1);
        }
        Ok(())
    };
    for (k, r) in ce.iter().enumerate() {
        if !is_free(ce_free, k) {
            bump(super::emit::patch::ce_patch(r))?;
        }
    }
    for s in slots {
        // A merged permanent holds the abilities of its lower cards (CR 702.140e).
        if s.zone != zone::NONE && (s.status & status::CARRIED != 0 || s.pile != 0) {
            bump(super::emit::copy_val::patch(s.base))?;
        }
    }
    for (k, l) in lki.iter().enumerate() {
        if !is_free(lki_free, k) {
            bump(super::emit::patch::lki_patch(&l.chars_copy))?;
        }
    }
    // The target images of the frames (CR 608.2h).
    let u16_at = |o: usize| {
        let b = frames.get(o..o + 2).and_then(|b| b.try_into().ok());
        usize::from(b.map_or(0, u16::from_le_bytes))
    };
    let mut at = usize::from(control.top);
    for _ in 0..control.depth {
        use super::emit::{frame, has_replace_patches, ids_from_bits, replace_frame_patches};
        let sz = u16_at(at + frame::SIZE);
        for id in super::emit::image_patches(frames, at, sz) {
            bump(id)?;
        }
        let repl = replace_frame_patches(slots.len(), frames, at, sz);
        if has_replace_patches(&repl) {
            let mut ids = [0u8; 80];
            let n = ids_from_bits(repl, &mut ids);
            for &id in ids.iter().take(n) {
                bump(id)?;
            }
        }
        at = u16_at(at + frame::BELOW);
    }
    for (k, p) in patches.iter().enumerate() {
        let id = (k + 1) as u8;
        if is_free(patches_free, k) {
            if *p != crate::store::d11_copy_faces::Patch::ZERO {
                return Err(PatchError::FreeNotZero(id));
            }
        } else {
            bump(p.parent)?;
        }
    }
    for (k, p) in patches.iter().enumerate() {
        if !is_free(patches_free, k) {
            let counted = counts.get(k).copied().unwrap_or(0);
            if u16::from(p.refs) != counted {
                return Err(PatchError::RefMismatch {
                    id: (k + 1) as u8,
                    stored: p.refs,
                    counted,
                });
            }
        }
    }
    Ok(())
}

/// The store's patch-pool refcount invariant (11 "Invariants and verify").
pub trait PatchRefs {
    /// `Ok` when every live patch's `refs` equals its scanned holders and every
    /// free patch row is zero; otherwise the first fault.
    fn check_patches(&self) -> Result<(), PatchError>;
}

macro_rules! patch_refs {
    ($m:ident) => {
        impl PatchRefs for crate::store::$m::Store {
            fn check_patches(&self) -> Result<(), PatchError> {
                check_patches(
                    &self.slots,
                    &self.ce,
                    &self.ce_free,
                    &self.lki,
                    &self.lki_free,
                    (&self.patches, &self.patches_free),
                    (&self.frames, &self.control),
                )
            }
        }
    };
}

patch_refs!(n2);
patch_refs!(n4);
patch_refs!(n8);
