//! Seat view agreement (docs/hld/12-state-blob.md "Invariants and verify"):
//! for every seat, `gx-blob::redact` of a store's blob equals the blob of the
//! store as `gx-view::seat_view` shows it to that seat; hidden hands,
//! libraries and a face-down permanent known to its controller only (CR
//! 400.2, 708.2, 708.5) lose their card, face, copiable values, commander
//! marker and linked-ability values; public objects keep everything. The
//! redacted blob decodes (its hash is sealed). Runs armed: no allocation.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::redact::{N4, cover};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::seat_view;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = 4;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> u32 {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
        .unwrap()
        .to_u32()
}

/// Each seat: 5 library cards, 3 in hand, one in the graveyard and two
/// permanents; seat 1's second permanent face down; a commander marker on a
/// hand card; a linked-ability record on a hand card and on a permanent.
fn game() -> (Box<St>, [u32; 3]) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    let mut slot = 0u32;
    let mut put = |g: &mut St, d: &mut Dv, z: u8, s: usize| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + slot) | (s as u32) << 24);
        slot += 1;
        em(g, d, ev)
    };
    let mut keep = [0u32; 3];
    for s in 0..N {
        for _ in 0..5 {
            put(&mut g, &mut d, zone::library(s), s);
        }
        for i in 0..3 {
            let r = put(&mut g, &mut d, zone::hand(s), s);
            if s == 2 && i == 0 {
                keep[0] = r;
            }
        }
        put(&mut g, &mut d, zone::graveyard(s), s);
        for i in 0..2 {
            let r = put(&mut g, &mut d, zone::battlefield(N), s);
            if s == 1 && i == 1 {
                em(&mut g, &mut d, Event::new(K::TurnFaceDown, 0).with_a(r));
                keep[1] = r;
            }
            if s == 3 && i == 0 {
                keep[2] = r;
            }
        }
    }
    // Fixtures written straight into the test's store (not play): a
    // commander marker and two linked-ability records.
    g.slots[(keep[0] & 0xffff) as usize].cmdr = 1;
    g.links[0].owner = keep[0];
    g.links[0].value = 77;
    g.links[1].owner = keep[2];
    g.links[1].value = 88;
    (g, keep)
}

#[test]
fn redact_equals_the_seat_view_for_every_seat() {
    let (g, keep) = game();
    let mut blob = vec![0u8; n4::Store::BYTES];
    let mut seat_blob = vec![0u8; n4::Store::BYTES];
    let mut view_blob = vec![0u8; n4::Store::BYTES];
    let mut copy = Box::new(*g);
    let mut back = Box::new(St::EMPTY);
    let armed = gx_alloc::check::arm();
    let end = g.encode(&mut blob).unwrap();
    for seat in 0..N as u8 {
        let k = cover(&N4, &blob[..end], seat, &mut seat_blob).unwrap();
        assert_eq!(k, end);
        *copy = *g;
        let hid = seat_view::redact_slots(&mut copy.slots, seat, N);
        let links = seat_view::redact_links(&mut copy.links, (&copy.slots, &copy.seat_facts), seat, N);
        // No frames are pushed here: nothing to clear.
        assert_eq!(
            seat_view::redact_frames(&mut copy.frames, &copy.control, &copy.slots, seat, N),
            0
        );
        seat_view::redact_counts(&mut copy.frames, &mut copy.control, seat);
        seat_view::redact_rows(&mut copy.frames, &mut copy.control, &copy.slots, seat, N);
        seat_view::redact_hidden(
            &mut copy.slots,
            &mut copy.facts,
            &mut copy.order,
            &copy.zones,
            &mut copy.lki,
            seat,
            N,
        );
        // 3 hands of 3 and 4 libraries of 5; the face-down permanent for
        // all but its controller.
        assert_eq!(hid, 9 + 20 + usize::from(seat != 1), "seat {seat}");
        assert_eq!(links, usize::from(seat != 2), "the hand card's link only");
        // The generator is no part of a view: only the blob's copy blanks it (CR 401.2).
        copy.header.rng = gx_state::store::d01_store_identity_zones::Header::ZERO.rng;
        let e2 = copy.encode(&mut view_blob).unwrap();
        assert_eq!(e2, end);
        assert!(
            seat_blob[..end] == view_blob[..end],
            "seat {seat}: redact and seat_view disagree"
        );
        back.decode(&seat_blob[..end]).unwrap();
        let hand = (keep[0] & 0xffff) as usize;
        let down = (keep[1] & 0xffff) as usize;
        let public = (keep[2] & 0xffff) as usize;
        assert_eq!(
            back.slots[hand].card != 0,
            seat == 2,
            "400.2: own hand only"
        );
        assert_eq!(back.slots[hand].cmdr != 0, seat == 2);
        assert_eq!(
            back.slots[down].card != 0,
            seat == 1,
            "708.5: controller only"
        );
        assert_ne!(
            back.slots[down].status & zone::status::FACE_DOWN,
            0,
            "face down is public"
        );
        assert_eq!(back.slots[public].card, g.slots[public].card, "public");
        assert_eq!(back.links[1].value, 88);
        assert_eq!(back.links[0].value == 77, seat == 2, "607: hidden owner");
        assert_eq!(back.slots[hand].zone, g.slots[hand].zone, "zone stays");
        assert_eq!(back.slots[hand].owner(), 2, "owner stays");
    }
    assert_eq!(armed.disarm(), 0);
}

/// `seat_view::sees_at`, the per-slot query: own hand yes, others' no, a
/// library card for nobody, a free slot for nobody.
#[test]
fn sees_is_the_known_mask_of_a_live_slot() {
    let (g, keep) = game();
    let hand = (keep[0] & 0xffff) as usize;
    let armed = gx_alloc::check::arm();
    assert!(seat_view::sees_at(&g.slots, hand, 2, N));
    assert!(!seat_view::sees_at(&g.slots, hand, 0, N));
    assert!(!seat_view::sees_at(&g.slots, 0, 0, N), "library");
    assert!(!seat_view::sees_at(&g.slots, n4::S - 1, 0, N), "free slot");
    assert!(!seat_view::sees_at(&g.slots, n4::S, 0, N), "past the end");
    assert_eq!(armed.disarm(), 0);
}
