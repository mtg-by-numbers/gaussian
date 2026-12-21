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
    (g.header.spells_prev_active, g.header.spells_prev_max) = (3, 5);
    (g.header.day_night, g.header.options) = (2, 9);
    (g.header.planar_ctl, g.header.nest_depth) = (1, 4);
    (g.header.markers, g.header.marker_drop) = (0x0102, 0x0304);
    g.header.slot_high = 40;
    g.header.ce_clock = 0x1234;
    g.header.ce_watch = 0x5678;
    g.header.damaged = 0x9abc;
    g
}

#[test]
fn a_header_record_past_the_seat_fields_restores_in_place() {
    // Every whole field, single bytes, and ranges across fields and across
    // the seat-field line.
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

/// Every byte of the header comes back from the image: 64 bytes that all
/// differ from each other go in and come out, and into a header of zeros.
/// The bytes 46 to 55 were left out until a fold first wrote one of them
/// (CR 732.2), and a rollback then kept the new value.
#[test]
fn the_header_image_carries_every_field() {
    let bytes: [u8; header_at::END] = core::array::from_fn(|i| i as u8 + 1);
    let mut g = n4::Store::EMPTY;
    let mut r = g.regions();
    r.set_header_image(&bytes);
    assert_eq!(r.header_image(), bytes);
}

/// The image path `Restore::slot` used before field-level restore.
fn slot_image_restore<B: MarkOps>(t: &mut Restore<'_, '_, '_, B>, si: usize, off: usize, p: &[u8]) {
    let old = t.r.slots[si];
    let (was, linked) = (old.status, old.attached);
    let mut b = bytes::slot_to_bytes(&old);
    b[off..off + p.len()].copy_from_slice(p);
    let new = bytes::slot_from_bytes(&b);
    t.r.slots[si] = new;
    let f = slot_restore_facets(off, p.len(), was, new.status);
    t.d.set_dirty_slot(si, f);
    t.facets |= f;
    if off < slot_at::ATTACHED + 4 && off + p.len() > slot_at::ATTACHED {
        for h in super::attach::hosts_moved(linked, new.attached)
            .into_iter()
            .flatten()
        {
            t.d.set_dirty_slot(usize::from(h), facet::ATTACH);
        }
    }
}

/// The image path `Restore::seat` used before field-level restore.
fn seat_image_restore<B: MarkOps>(t: &mut Restore<'_, '_, '_, B>, s: usize, off: usize, p: &[u8]) {
    let old = t.r.seats[s];
    let mut b = bytes::seat_to_bytes(&old);
    b[off..off + p.len()].copy_from_slice(p);
    t.r.seats[s] = bytes::seat_from_bytes(&b);
    let f = verify::seat_range_facets(off, p.len());
    t.d.set_dirty_seat(s, f);
    t.facets |= f;
}

/// Field-level `save_slot` and `Restore::slot` are bit-for-bit identical to
/// full 64-byte image save/restore across every field, combined ranges,
/// single-byte slices, and the full slot image.
#[test]
fn slot_field_save_and_restore_match_image_path() {
    let init_bytes: [u8; SLOT_BYTES] =
        core::array::from_fn(|i| (i as u8).wrapping_mul(13).wrapping_add(1));
    let mut g_base = n4::Store::EMPTY;
    g_base.slots[7] = bytes::slot_from_bytes(&init_bytes);
    // Give `attached` a valid host ObjRef so `hosts_moved` exercises both old and new hosts.
    g_base.slots[7].attached = ObjRef {
        slot: 3,
        incarnation: 2,
    }
    .to_u32();
    let base_bytes = bytes::slot_to_bytes(&g_base.slots[7]);

    let cases: &[(usize, usize)] = &[
        (slot_at::INCARNATION, 2),
        (slot_at::CARD, 2),
        (slot_at::CARD, 3),
        (slot_at::FACE, 1),
        (slot_at::ZONE, 1),
        (slot_at::OWNER, 1),
        (slot_at::KNOWN, 1),
        (slot_at::STATUS, 2),
        (slot_at::DAMAGE, 2),
        (slot_at::STATUS, 4),
        (slot_at::TIMESTAMP, 4),
        (slot_at::ATTACHED, 4),
        (slot_at::STACK_SOURCE, 4),
        (slot_at::COUNTERS_0, 4),
        (slot_at::COUNTERS_1, 4),
        (slot_at::COUNTERS_2, 4),
        (slot_at::SPILL, 2),
        (slot_at::CAST_X, 2),
        (slot_at::CAST_FLAGS, 2),
        (slot_at::STACK_ABILITY, 2),
        (slot_at::TARGETS_AT, 2),
        (slot_at::CHOICE_AT, 2),
        (slot_at::PILE, 2),
        (slot_at::CAST_AS, 1),
        (slot_at::DOWN, 1),
        (slot_at::BASE, 4),
        (slot_at::ORIGIN, 2),
        (slot_at::ORIGIN, 3),
        (slot_at::CMDR, 1),
        (slot_at::CTL_BASE, 1),
        (slot_at::ATTACH_HEAD, 2),
        (slot_at::ATTACH_NEXT, 2),
        // Non-field/sub-field/cross-field/full ranges.
        (0, slot_at::STATUS),
        (slot_at::STATUS, 1),
        (slot_at::STATUS + 1, 2),
        (slot_at::ATTACHED + 1, 2),
        (slot_at::TIMESTAMP + 2, 4),
        (0, SLOT_BYTES),
    ];

    for &(off, len) in cases {
        // 1) Verify `save_slot` writes the exact same journal bytes as `slot_to_bytes`.
        let mut g_save = g_base;
        let _h = g_save
            .regions()
            .mb
            .open(MarkState {
                top: 0,
                used: 0,
                depth: 0,
                cflags: 0,
                decision: [0; 8],
            })
            .unwrap();
        let before_head = g_save.regions().mb.head();
        g_save.regions().save_slot(7, off, len, 9).unwrap();

        let mut g_ref = g_base;
        let _h2 = g_ref
            .regions()
            .mb
            .open(MarkState {
                top: 0,
                used: 0,
                depth: 0,
                cflags: 0,
                decision: [0; 8],
            })
            .unwrap();
        g_ref
            .regions()
            .save::<{ region::SLOT }>(7, off, &base_bytes[off..off + len], 9)
            .unwrap();
        assert_eq!(
            g_save.regions().mb.head(),
            g_ref.regions().mb.head(),
            "save_slot head mismatch at {off}+{len}"
        );
        assert!(g_save == g_ref, "save_slot buffer mismatch at {off}+{len}");
        assert!(g_save.regions().mb.head() > before_head);

        // 2) Verify `Restore::slot` matches the full-image restore path bit-for-bit.
        let mut payload: [u8; SLOT_BYTES] =
            core::array::from_fn(|i| (i as u8).wrapping_mul(29).wrapping_add(off as u8 + 3));
        if off == slot_at::ATTACHED && len == 4 {
            payload[..4].copy_from_slice(
                &ObjRef {
                    slot: 9,
                    incarnation: 4,
                }
                .to_u32()
                .to_le_bytes(),
            );
        }
        let p = &payload[..len];
        let rec = UndoRec {
            region: region::SLOT,
            len: len as u8,
            target: 7,
            offset: off as u16,
            event: 0,
        };
        let (mut g1, mut d1) = (g_base, n4::Derived::ZERO);
        let (mut g2, mut d2) = (g_base, n4::Derived::ZERO);
        let f1 = {
            let (mut r, mut dr) = (g1.regions(), d1.regions());
            let mut piles: crate::event::emit::pile::PilePool<'_> = (&mut [], &mut []);
            let mut t = Restore {
                r: &mut r,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            assert!(t.restore(&rec, p), "slot restore {off}+{len}");
            t.facets
        };
        let f2 = {
            let (mut r, mut dr) = (g2.regions(), d2.regions());
            let mut piles: crate::event::emit::pile::PilePool<'_> = (&mut [], &mut []);
            let mut t = Restore {
                r: &mut r,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            slot_image_restore(&mut t, 7, off, p);
            t.facets
        };
        assert!(g1 == g2, "slot restore store differs at {off}+{len}");
        assert!(d1 == d2, "slot restore derived differs at {off}+{len}");
        assert_eq!(f1, f2, "slot restore facets differ at {off}+{len}");
    }
}

/// Field-level `save_seat` and `Restore::seat` are bit-for-bit identical to
/// full 96-byte image save/restore across every field, mana_pool/commander
/// slices, cross-field ranges, and the full seat image.
#[test]
fn seat_field_save_and_restore_match_image_path() {
    let init_bytes: [u8; bytes::SEAT_BYTES] =
        core::array::from_fn(|i| (i as u8).wrapping_mul(17).wrapping_add(5));
    let mut g_base = n4::Store::EMPTY;
    g_base.seats[2] = bytes::seat_from_bytes(&init_bytes);
    let base_bytes = bytes::seat_to_bytes(&g_base.seats[2]);

    let cases: &[(usize, usize)] = &[
        (seat_at::MANA_POOL, 4),
        (seat_at::MANA_POOL + 12, 4),
        (seat_at::MANA_POOL + 60, 4),
        (seat_at::MANA_POOL, 64),
        (seat_at::COMMANDER, 1),
        (seat_at::COMMANDER + 4, 2),
        (seat_at::COMMANDER, 12),
        (seat_at::LIFE, 4),
        (seat_at::POISON, 2),
        (seat_at::RAD, 2),
        (seat_at::ENERGY, 2),
        (seat_at::SPEED, 1),
        (seat_at::DESIGNATIONS, 1),
        (seat_at::FLAGS, 1),
        (seat_at::TEAM, 1),
        (seat_at::RANGE, 1),
        (seat_at::HAND_MOD, 1),
        (seat_at::LIFE_MOD, 2),
        (seat_at::LANDS_PLAYED, 1),
        (seat_at::ADVENTURES, 1),
        // Cross-boundary and sub-field ranges.
        (seat_at::COMMANDER - 2, 6),
        (seat_at::LIFE - 2, 6),
        (seat_at::LIFE + 1, 2),
        (seat_at::POISON + 1, 3),
        (0, bytes::SEAT_BYTES),
    ];

    for &(off, len) in cases {
        let mut g_save = g_base;
        let _h = g_save
            .regions()
            .mb
            .open(MarkState {
                top: 0,
                used: 0,
                depth: 0,
                cflags: 0,
                decision: [0; 8],
            })
            .unwrap();
        g_save.regions().save_seat(2, off, len, 11).unwrap();

        let mut g_ref = g_base;
        let _h2 = g_ref
            .regions()
            .mb
            .open(MarkState {
                top: 0,
                used: 0,
                depth: 0,
                cflags: 0,
                decision: [0; 8],
            })
            .unwrap();
        g_ref
            .regions()
            .save::<{ region::SEAT }>(2, off, &base_bytes[off..off + len], 11)
            .unwrap();
        assert!(g_save == g_ref, "save_seat buffer mismatch at {off}+{len}");

        let payload: [u8; bytes::SEAT_BYTES] =
            core::array::from_fn(|i| (i as u8).wrapping_mul(31).wrapping_add(off as u8 + 7));
        let p = &payload[..len];
        let rec = UndoRec {
            region: region::SEAT,
            len: len as u8,
            target: 2,
            offset: off as u16,
            event: 0,
        };
        let (mut g1, mut d1) = (g_base, n4::Derived::ZERO);
        let (mut g2, mut d2) = (g_base, n4::Derived::ZERO);
        let f1 = {
            let (mut r, mut dr) = (g1.regions(), d1.regions());
            let mut piles: crate::event::emit::pile::PilePool<'_> = (&mut [], &mut []);
            let mut t = Restore {
                r: &mut r,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            assert!(t.restore(&rec, p), "seat restore {off}+{len}");
            t.facets
        };
        let f2 = {
            let (mut r, mut dr) = (g2.regions(), d2.regions());
            let mut piles: crate::event::emit::pile::PilePool<'_> = (&mut [], &mut []);
            let mut t = Restore {
                r: &mut r,
                d: &mut dr,
                piles: &mut piles,
                facets: 0,
                frames_hi: 0,
            };
            seat_image_restore(&mut t, 2, off, p);
            t.facets
        };
        assert!(g1 == g2, "seat restore store differs at {off}+{len}");
        assert!(d1 == d2, "seat restore derived differs at {off}+{len}");
        assert_eq!(f1, f2, "seat restore facets differ at {off}+{len}");
    }
}
