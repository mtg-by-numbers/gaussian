//! Seat redaction renumbers hidden library and hand cards so a seat's exported
//! copy reveals nothing about their original slot numbers, incarnations,
//! timestamps, facts or LKI links (CR 401.2, 402.3; docs/hld/12-state-blob.md
//! "Redact"), and a mid-resolution redacted seat copy is refused by the loader
//! with a named error (`Invalid::RedactedResolve`).

gx_alloc::install!();

use gx_blob::redact::{Room, redact};
use gx_blob::{CodecError, Invalid, StoreCodec};
use gx_state::event::emit::{
    NO_BODY, RESOLVE_KIND, frame_bytes, library_order::order_head,
};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{n2, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = 4;

fn em(g: &mut St, d: &mut Dv, ev: Event, payload: &[u16]) -> u32 {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, payload)
        .unwrap()
        .to_u32()
}

fn seat_blob(g: &St, seat: u8) -> Vec<u8> {
    let mut raw = vec![0u8; St::MAX_BYTES];
    let mut out = vec![0u8; St::MAX_BYTES];
    let n = g.encode(&mut raw).unwrap();
    let k = redact(&raw[..n], seat, &mut Box::new(Room::<St>::ZERO), &mut out).unwrap();
    out.truncate(k);
    out
}

/// Sets up a four-seat board where p1 (seat 0) knows the top three cards
/// `@a`, `@b`, `@c` of p2's (seat 1's) library, plus fillers and p2's hand.
/// Returns `(store, derived, [a, b, c])`.
fn known_library_board() -> (Box<St>, Box<Dv>, [u16; 3]) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut d = Box::new(Dv::ZERO);
    let mut next_slot = 0u32;
    let mut put = |g: &mut St, d: &mut Dv, z: u8, owner: usize, card: u32| -> u16 {
        let si = next_slot as u16;
        let ev = Event::zone_move(0, next_slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card | (owner as u32) << 24);
        next_slot += 1;
        em(g, d, ev, &[]);
        si
    };
    // Give p2 two cards in hand first, then @a, @b, @c on top of p2's library, then 5 fillers.
    put(&mut g, &mut d, zone::hand(1), 1, 201);
    put(&mut g, &mut d, zone::hand(1), 1, 202);
    let a = put(&mut g, &mut d, zone::library(1), 1, 101);
    let b = put(&mut g, &mut d, zone::library(1), 1, 102);
    let c = put(&mut g, &mut d, zone::library(1), 1, 103);
    for k in 0..5u32 {
        put(&mut g, &mut d, zone::library(1), 1, 300 + k);
    }
    // p1 looks at @a, @b, @c in p2's library.
    for si in [a, b, c] {
        let o = g.obj(si).unwrap().to_u32();
        em(&mut g, &mut d, Event::new(K::LookAt, 1).with_a(o).with_b(1 << 0), &[]);
    }
    (g, d, [a, b, c])
}

/// Applies p2's scry 2 of `(a, b)`: conceals both from p1, shows both to p2,
/// and sends `bottomed` to the bottom of p2's library (leaving the other on top).
fn scry_one_to_bottom(g: &mut St, d: &mut Dv, top_two: [u16; 2], bottomed: u16) {
    for si in top_two {
        let o = g.obj(si).unwrap().to_u32();
        em(g, d, Event::new(K::Conceal, 2).with_a(o).with_b(1 << 0), &[]);
        em(g, d, Event::new(K::LookAt, 2).with_a(o).with_b(1 << 1), &[]);
    }
    let words = [order_head(1, true), bottomed];
    let ev = Event::new(K::LibraryOrder, 2).with_seat(1).with_c(0);
    em(g, d, ev, &words);
}

/// CR 401.2: p1 knows `@a`, `@b`, `@c` in p2's library; p2 scries 2 and puts
/// one on the bottom. Comparing p1's exported copy before and after must reveal
/// nothing about whether `@a` or `@b` went to the bottom — p1's post-scry copy
/// must be byte-identical in both branches, and remain identical even after p2
/// draws the top card into p2's hand.
#[test]
fn p2_scry_to_bottom_does_not_leak_slot_numbers_to_p1() {
    let (base_g, base_d, [a, b, c]) = known_library_board();
    let p1_before = seat_blob(&base_g, 0);
    let mut dec_before = Box::new(St::EMPTY);
    dec_before.decode(&p1_before).unwrap();
    assert_eq!(dec_before.slots[usize::from(a)].card, 101);
    assert_eq!(dec_before.slots[usize::from(b)].card, 102);
    assert_eq!(dec_before.slots[usize::from(c)].card, 103);

    // Branch A: p2 scries @a to bottom, keeps @b on top.
    let (mut ga, mut da) = (base_g.clone(), base_d.clone());
    scry_one_to_bottom(&mut ga, &mut da, [a, b], a);
    // Branch B: p2 scries @b to bottom, keeps @a on top.
    let (mut gb, mut db) = (base_g.clone(), base_d.clone());
    scry_one_to_bottom(&mut gb, &mut db, [a, b], b);

    let p1_after_a = seat_blob(&ga, 0);
    let p1_after_b = seat_blob(&gb, 0);
    assert_eq!(
        p1_after_a, p1_after_b,
        "p1's exported copy after scry must not distinguish which card went to the bottom"
    );
    // p1 still knows @c, and neither branch reveals @a or @b.
    let mut dec_a = Box::new(St::EMPTY);
    dec_a.decode(&p1_after_a).unwrap();
    assert_eq!(dec_a.slots[usize::from(c)].card, 103, "p1 still knows @c");
    assert_eq!(dec_a.slots[usize::from(a)].card, 0);
    assert_eq!(dec_a.slots[usize::from(b)].card, 0);

    // p2 (the scrier) still sees the difference between the two orders.
    assert_ne!(seat_blob(&ga, 1), seat_blob(&gb, 1), "p2 knows which went bottom");

    // Now p2 draws the top card into p2's hand in both branches: p1 still cannot tell.
    for (g, d) in [(&mut ga, &mut da), (&mut gb, &mut db)] {
        let top = g.zone_slots(zone::library(1))[0];
        let o = g.obj(top).unwrap().to_u32();
        let hand = pack_dest(zone::hand(1), Pos::Bottom);
        em(g, d, Event::zone_move(3, o, hand, Cause::Effect), &[]);
    }
    assert_eq!(
        seat_blob(&ga, 0),
        seat_blob(&gb, 0),
        "p1 must not tell which scried card was drawn into p2's hand"
    );
}

/// CR 401.2: a card bounced from the battlefield to p2's library carries a
/// higher incarnation, a newer timestamp, facts bits and an LKI `new_ref`.
/// After p2 scries it to the bottom vs leaves it on top, p1's exported copy
/// must still be byte-identical.
#[test]
fn bounced_card_metadata_and_lki_do_not_leak_after_scry() {
    let (mut base_g, mut base_d, [a, b, _c]) = known_library_board();
    // Bounce @a to battlefield and back to top of p2's library so its incarnation,
    // timestamp, facts and LKI differ sharply from @b's.
    let oa = base_g.obj(a).unwrap().to_u32();
    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    let oa = em(&mut base_g, &mut base_d, Event::zone_move(4, oa, bf, Cause::Effect), &[]);
    let lib_top = pack_dest(zone::library(1), Pos::Top);
    let oa = em(&mut base_g, &mut base_d, Event::zone_move(5, oa, lib_top, Cause::Effect), &[]);
    base_g.facts[usize::from(a)] = 0x1234_5678_9abc_def0;
    base_g.lki[0].old = oa;
    base_g.lki[0].new_ref = oa;
    base_g.lki[0].refs = 1;
    zone::set_bit(&mut base_g.lki_free, 0, false);
    // p1 sees @a on top again.
    em(&mut base_g, &mut base_d, Event::new(K::LookAt, 6).with_a(oa).with_b(1 << 0), &[]);

    let (mut ga, mut da) = (base_g.clone(), base_d.clone());
    scry_one_to_bottom(&mut ga, &mut da, [a, b], a);
    let (mut gb, mut db) = (base_g.clone(), base_d.clone());
    scry_one_to_bottom(&mut gb, &mut db, [a, b], b);

    assert_eq!(
        seat_blob(&ga, 0),
        seat_blob(&gb, 0),
        "incarnation, timestamp, facts or LKI must not leak which card went to bottom"
    );
}

/// Redacting a redacted blob is idempotent, and works across all seat layouts (n2, n4, n8).
#[test]
fn redact_is_idempotent_across_layouts() {
    macro_rules! check_layout {
        ($m:ident) => {{
            // A frame of its own: a debug build makes each box on the stack first.
            fn check() {
            let mut g = Box::new($m::Store::EMPTY);
            let mut d = Box::new($m::Derived::ZERO);
            for slot in 0..6u32 {
                let z = if slot < 4 { zone::library(1) } else { zone::hand(1) };
                let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b((50 + slot) | (1u32 << 24));
                emit::<NoJournal, (), $m::Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
            }
            // Reverse top two cards in p2's library.
            let words = [order_head(1, true), 0];
            emit::<NoJournal, (), $m::Store>(
                &mut g,
                &mut d,
                &mut (),
                &Event::new(K::LibraryOrder, 1).with_seat(1).with_c(0),
                &words,
            )
            .unwrap();
            let mut raw = vec![0u8; <$m::Store as StoreCodec>::MAX_BYTES];
            let n = g.encode(&mut raw).unwrap();
            let mut once = vec![0u8; n];
            let mut twice = vec![0u8; n];
            let mut room = Box::new(Room::<$m::Store>::ZERO);
            let k1 = redact(&raw[..n], 0, &mut room, &mut once).unwrap();
            let k2 = redact(&once[..k1], 0, &mut room, &mut twice).unwrap();
            assert_eq!(&once[..k1], &twice[..k2], stringify!($m));
            let mut back = Box::new($m::Store::EMPTY);
            back.decode(&once[..k1]).unwrap();
            }
            check();
        }};
    }
    check_layout!(n2);
    check_layout!(n4);
    check_layout!(n8);
}

/// A seat's redacted copy taken in the middle of a resolution has its `Resolve`
/// registers blanked and is refused by `StoreCodec::decode` with
/// `CodecError::Invalid(Invalid::RedactedResolve)` (leaving the target store
/// untouched), while `decode_view` still loads it for inspection.
#[test]
fn mid_resolution_redacted_copy_is_refused_by_decode_with_named_error() {
    let (mut g, mut d, _) = known_library_board();
    let ev = Event::new(K::FramePush, 1)
        .with_a(NO_BODY)
        .with_c(frame_bytes(RESOLVE_KIND, FrameResolve::SIZE, 0));
    em(&mut g, &mut d, ev, &[]);
    let seat_copy = seat_blob(&g, 0);

    let mut into = Box::new(St::EMPTY);
    into.seats[0].life = 17;
    let before = *into;
    assert_eq!(
        into.decode(&seat_copy),
        Err(CodecError::Invalid(Invalid::RedactedResolve))
    );
    assert!(*into == before, "a refused decode must not modify the store");

    // Inspection via decode_view still succeeds.
    into.decode_view(&seat_copy).unwrap();
}

/// CR 401.2, 701.24a: nobody may know how a library will be shuffled. A copy with the generator of the game
/// would let its holder compute that, so it carries none, for a player and for a spectator alike.
#[test]
fn a_seat_copy_holds_no_generator() {
    let (g, _d, _) = known_library_board();
    assert!(g.rng().is_some(), "the game itself draws from one");
    for seat in 0..=N as u8 {
        let mut copy = Box::new(St::EMPTY);
        copy.decode_view(&seat_blob(&g, seat)).unwrap();
        assert!(copy.rng().is_none(), "the copy of seat {seat} tells the next shuffles");
    }
}
