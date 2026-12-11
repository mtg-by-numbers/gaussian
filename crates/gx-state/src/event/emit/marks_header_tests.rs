//! #354: a header record at or past the seat fields restores in place, with
//! no header image and no seat diff, and leaves exactly what the image path
//! leaves: the store, every dirty bit and generation, and the restored facets.

use super::*;
use crate::store::n4;
use core::sync::atomic::Ordering;

/// The image path every header record took before #354, kept here for the
/// comparison.
fn image_path<B: MarkOps>(t: &mut Restore<'_, '_, '_, B>, off: usize, p: &[u8]) {
    let old = t.r.header_image();
    let mut b = old;
    b[off..off + p.len()].copy_from_slice(p);
    t.r.set_header_image(&b);
    t.header_seats(&old, &b);
    t.facets |= verify::header_range_facets(off, p.len());
}

/// A store whose header fields are all non-zero.
fn store() -> n4::Store {
    let mut g = n4::Store::EMPTY;
    g.header.seat_fields = [4, 1, 2, 3, 0b0100, 0, 1, 0];
    g.header.rng = [7; 32];
    g.header.next_ts = 900;
    g.header.batch_next = 300;
    g.header.slot_high = 40;
    g.header.ce_clock = 0x1234;
    g.header.ce_watch = 0x5678;
    g.header.damaged = 0x9abc;
    g
}

#[test]
fn a_header_record_past_the_seat_fields_restores_in_place() {
    // Every whole field, single bytes, the bytes the image does not carry
    // (46 to 55), and ranges across fields and across the seat-field line.
    let cases = [
        (0, 1),
        (1, 1),
        (2, 1),
        (3, 1),
        (4, 1),
        (5, 1),
        (6, 1),
        (7, 1),
        (0, 8),
        (6, 4),
        (8, 32),
        (8, 1),
        (20, 4),
        (40, 4),
        (41, 2),
        (44, 2),
        (44, 1),
        (46, 2),
        (48, 1),
        (50, 4),
        (56, 2),
        (57, 3),
        (56, 8),
        (58, 2),
        (60, 2),
        (62, 2),
        (39, 6),
        (8, 50),
        (0, header_at::END),
    ];
    for (off, len) in cases {
        let bytes: [u8; header_at::END] =
            core::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(off as u8 + 1));
        let p = &bytes[..len];
        let rec = UndoRec {
            region: region::HEADER,
            len: len as u8,
            target: 0,
            offset: off as u16,
            event: 0,
        };
        let (mut g1, mut d1) = (store(), n4::Derived::ZERO);
        let (mut g2, mut d2) = (g1, d1);
        let before = HEADER_SEATS.load(Ordering::Relaxed);
        let now = {
            let (mut r, mut dr) = (g1.regions(), d1.regions());
            let mut piles: crate::event::emit::pile::PilePool<'_> = (&mut [], &mut []);
            let mut t = Restore {
                r: &mut r,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            assert!(t.restore(&rec, p), "record {off}+{len} restores");
            t.facets
        };
        let entered = HEADER_SEATS.load(Ordering::Relaxed) - before;
        let was = {
            let (mut r, mut dr) = (g2.regions(), d2.regions());
            let mut piles: crate::event::emit::pile::PilePool<'_> = (&mut [], &mut []);
            let mut t = Restore {
                r: &mut r,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            image_path(&mut t, off, p);
            t.facets
        };
        assert!(g1 == g2, "record {off}+{len}: the store differs");
        assert!(d1 == d2, "record {off}+{len}: the dirty bits differ");
        assert_eq!(now, was, "record {off}+{len}: the facets differ");
        assert_eq!(
            entered,
            u32::from(off < SEAT_FIELD_END),
            "record {off}+{len}: the seat diff runs only for a seat field"
        );
    }
}
