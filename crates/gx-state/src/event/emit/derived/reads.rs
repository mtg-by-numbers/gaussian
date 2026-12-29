//! The store facets each view reads (03 "Incremental behaviour", 06 to 09),
//! and the sets `emit`'s slot marking derives from them: which views a bump
//! makes stale, which facets any view reads, which only on seats.

use super::{OWED_READS, VIEWS};
use crate::event::WRITES;
use crate::event::facet::{self, FacetSet};

/// The store facets each view reads, on slots or seats, by view id (06 to 09;
/// gx-view's `derive::SPECS` asserts its inputs equal these at compile time).
/// Views 5 to 15 read nothing yet.
pub const VIEW_READS: [FacetSet; VIEWS] = [
    // ce (06)
    facet::ZONE
        | facet::INCARNATION
        | facet::CE
        | facet::CHARS_BASE
        | facet::CONTROLLER
        | facet::TIMESTAMP
        | facet::ATTACH
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::DESIGNATION
        | facet::STICKERS
        | facet::COUNTERS,
    // chars (06)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::COUNTERS
        | facet::TIMESTAMP
        | facet::ATTACH
        | facet::CONTROLLER
        | facet::OWNER
        | facet::DESIGNATION
        | facet::CE
        | facet::TAPPED
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::COMBAT
        | facet::CONTROL_SINCE
        | facet::STACK
        | facet::PILE
        | facet::STICKERS
        | facet::SEAT_STATUS,
    // trig_index (08)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::DELAYED,
    // repl_index (07)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::PHASING
        | facet::FACE_DOWN
        | facet::DESIGNATION
        | facet::LINK
        | facet::CONTROLLER
        | facet::COUNTERS
        | facet::SHIELDS
        | facet::CE,
    // sba_cand (09), which also keeps the activation sets (05)
    facet::ZONE
        | facet::INCARNATION
        | facet::CHARS_BASE
        | facet::DAMAGE
        | facet::DEATHTOUCHED
        | facet::COUNTERS
        | facet::CONTROLLER
        | facet::PHASING
        | facet::ATTACH
        | facet::TIMESTAMP
        | facet::LIFE
        | facet::SEAT_COUNTERS
        | facet::SEAT_STATUS
        | facet::CMDR_DAMAGE
        | facet::GAME
        | facet::DESIGNATION
        | facet::SEAT_MARKS,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
];

/// The views a bump of facets `f` makes stale: those whose [`VIEW_READS`]
/// meet `f`, as a mask of view bits.
pub const fn stale_of(f: FacetSet) -> u32 {
    let (mut m, mut bit) = (0u32, 1u32);
    let mut rest: &[FacetSet] = &VIEW_READS;
    while let [r, tail @ ..] = rest {
        if *r & f != 0 {
            m |= bit;
        }
        bit <<= 1;
        rest = tail;
    }
    m
}

/// [`stale_of`] of each kind's write-set, by kind ordinal: what `emit` clears
/// from the fresh mask (one load per event).
pub const STALES: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut out: &mut [u32] = &mut t;
    let mut src: &[FacetSet] = &WRITES;
    while let ([o, out_tail @ ..], [w, src_tail @ ..]) = (out, src) {
        *o = stale_of(*w);
        out = out_tail;
        src = src_tail;
    }
    t
};

/// The slot facets `chars` reads: its `SLOT_INPUTS` in gx-view, which asserts
/// its equality at compile time. A slot marking that meets it sets the slot's
/// `chars`-only dirty-summary bit ([`CHARS_SET`](super::DerivedRegions::CHARS_SET)), so a `chars` refresh walks
/// only slots it has something to read in (06 "Incremental behaviour").
/// [`VIEW_READS`]' `chars` row is this set plus the seat header facet
/// `SEAT_STATUS`, which no slot mask holds.
pub const CHARS_READS: FacetSet = VIEW_READS[1] & !facet::SEAT_STATUS;

/// Every facet some view reads: a slot marking that meets it sets the
/// slot's dirty-summary bit (03 "Incremental behaviour").
pub const ANY_READ: FacetSet = {
    let mut m = 0;
    let mut rest: &[FacetSet] = &VIEW_READS;
    while let [r, tail @ ..] = rest {
        m |= *r;
        rest = tail;
    }
    m
};

/// Every facet some view reads on slots: `ce`'s row (it reads nothing on
/// seats or the header), `chars`' slot facets ([`CHARS_READS`]), the owed
/// views' slot facets ([`OWED_READS`]), and the whole row of every view not
/// split into slot and seat inputs yet (views 5 to 15, which read nothing
/// today), so the set only errs towards keeping a facet. gx-view's specs
/// assert the three exact rows against their `slot_inputs`.
pub const SLOT_READS: FacetSet = {
    let mut m = VIEW_READS[0] | CHARS_READS;
    let mut owed: &[FacetSet] = &OWED_READS;
    while let [r, tail @ ..] = owed {
        m |= *r;
        owed = tail;
    }
    let (mut rest, mut v): (&[FacetSet], usize) = (&VIEW_READS, 0);
    while let [r, tail @ ..] = rest {
        if v >= 5 {
            m |= *r;
        }
        v += 1;
        rest = tail;
    }
    m
};

/// Facets views read only on seats or the header (a seat's life, status,
/// counters, commander damage and game flags; the delayed and shield pools'
/// generations): no view tests them in a slot mask, so a slot marking drops
/// them ([`DerivedRegions::set_dirty_slot`](super::DerivedRegions::set_dirty_slot)). A `Draw` writes `SEAT_STATUS`
/// with every library card it marks (its drew-from-empty flag, CR 704.5b).
pub const SEAT_ONLY_READS: FacetSet = ANY_READ & !SLOT_READS;
const _: () = assert!(SLOT_READS & !ANY_READ == 0);
const _: () = assert!(SEAT_ONLY_READS & CHARS_READS == 0);
