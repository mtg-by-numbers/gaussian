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

/// CR 400.2, 400.7, 401.2, 402.3 (#7825): every stored reference and 16-bit link tag naming a
/// prior incarnation of a card that now lies in a hidden library or hand is rewritten by the one
/// `hidden_refs::stand_in` rule to the same non-zero stand-in `ObjRef`, keeping twin stores
/// byte-identical, preserving LKI equality across all fields, and staying idempotent.
#[test]
fn all_stored_refs_to_hidden_pile_card_map_to_equal_stand_in() {
    use gx_blob::canon::hidden_refs::STAND_IN_BASE;
    use gx_blob::canon::link_tag;
    use gx_state::store::ObjRef;

    let build = |which: u16| {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut d = Box::new(Dv::ZERO);
        let lib = pack_dest(zone::library(1), Pos::Bottom);
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        // Create 8 cards for p2 in slots 0..8; `which` starts on the battlefield, the rest in library.
        for slot in 0..8u16 {
            let dest = if slot == which { bf } else { lib };
            let ev = Event::zone_move(0, u32::from(slot), dest, Cause::Create)
                .with_b((100 + u32::from(slot)) | (1u32 << 24));
            em(&mut g, &mut d, ev, &[]);
        }
        let old_ref = g.obj(which).unwrap().to_u32();
        // Move `which` into p2's library (hidden from all 4 seats).
        em(&mut g, &mut d, Event::zone_move(1, old_ref, lib, Cause::Effect), &[]);

        // Push a stack ability at slot 20 whose `stack_source` is `old_ref`.
        em(
            &mut g,
            &mut d,
            Event::new(K::PushAbility, 2)
                .with_seat(1)
                .with_a(20)
                .with_b(old_ref)
                .with_c(1),
            &[],
        );

        // Populate every remaining reference class with `old_ref` and its 16-bit link tag.
        zone::set_bit(&mut g.lki_free, 0, false);
        g.lki[0].old = old_ref;
        g.lki[0].from = zone::battlefield(N);
        g.lki[0].to = zone::library(1);

        zone::set_bit(&mut g.pending_free, 0, false);
        g.pending[0].source = old_ref;
        g.pending[0].subject = old_ref;
        g.pending[0].group_at = 1; // A run of one from entry 0 (`stack_word`).

        zone::set_bit(&mut g.targets_free, 0, false);
        g.targets[0] = ObjRef::from_u32(old_ref);

        zone::set_bit(&mut g.delayed_free, 0, false);
        g.delayed[0].source = old_ref;
        g.delayed[0].named = old_ref;

        // Public permanent at slot 21 to hold a tag-valued link to `old_ref`.
        let pub_obj = em(
            &mut g,
            &mut d,
            Event::zone_move(0, 21, bf, Cause::Create).with_b(200),
            &[],
        );

        zone::set_bit(&mut g.links_free, 0, false);
        g.links[0].owner = old_ref;
        g.links[0].link = 0x7F5B; // public link kind

        zone::set_bit(&mut g.links_free, 1, false);
        g.links[1].owner = pub_obj;
        g.links[1].link = 0x0001; // card-link id (tag-valued)
        g.links[1].value = link_tag(old_ref);

        zone::set_bit(&mut g.trig_free, 0, false);
        g.trig_records[0].source = old_ref;

        zone::set_bit(&mut g.shields_free, 0, false);
        g.shields[0].source = old_ref;
        g.shields[0].recipient = old_ref;

        zone::set_bit(&mut g.ce_free, 0, false);
        g.ce[0].src = old_ref;
        g
    };

    let (ga, gb) = (build(2), build(5));
    let want = ObjRef {
        slot: STAND_IN_BASE,
        incarnation: 1,
    }
    .to_u32();
    let want_tag = (STAND_IN_BASE & 0x0FFF) | (1 << 12);

    for seat in 0..N as u8 {
        let ba = seat_blob(&ga, seat);
        let bb = seat_blob(&gb, seat);
        assert_eq!(ba, bb, "seat {seat}: twin copies must not leak hidden card's old slot");

        let mut seen = Box::new(St::EMPTY);
        seen.decode(&ba).expect("redacted copy decodes cleanly");
        assert_eq!(seen.slots[20].stack_source, want, "Slot::stack_source");
        assert_eq!(seen.lki[0].old, want, "Lki::old");
        assert_eq!(seen.pending[0].source, want, "Pending::source");
        assert_eq!(seen.pending[0].subject, want, "Pending::subject");
        assert_eq!(seen.targets[0].to_u32(), want, "targets[]");
        assert_eq!(seen.delayed[0].source, want, "Delayed::source");
        assert_eq!(seen.delayed[0].named, want, "Delayed::named");
        assert_eq!(seen.links[0].owner, want, "LinkedAbilityRecord::owner");
        assert_eq!(seen.links[1].value, want_tag, "LinkedAbilityRecord::value tag");
        assert_eq!(seen.trig_records[0].source, want, "TrigMark::source");
        assert_eq!(seen.shields[0].source, want, "Shield::source");
        assert_eq!(seen.shields[0].recipient, want, "Shield::recipient");
        assert_eq!(seen.ce[0].src, want, "CeRecord::src");

        // Idempotent: copy of a copy is identical.
        assert_eq!(seat_blob(&seen, seat), ba, "seat {seat}: copy of copy matches");
    }
}

/// CR 400.2, 607.2a: a 16-bit link tag of `0` on a live tag-valued link row
/// (`owner.incarnation != 0`) is the tag of slot 0 at incarnation 16 (not "no link").
/// Both `hidden_refs::stand_in` and `incarnation::renumber` must apply the same rule,
/// so twins with the hidden card at slot 0 vs slot 3 produce byte-identical seat copies.
#[test]
fn slot_zero_inc16_link_tag_uses_same_stand_in_as_other_slots() {
    use gx_blob::canon::hidden_refs::STAND_IN_BASE;
    use gx_blob::canon::link_tag;
    use gx_state::store::ObjRef;

    let build = |x_slot: u32| {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(9));
        let mut d = Box::new(Dv::ZERO);
        let lib = pack_dest(zone::library(1), Pos::Bottom);
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        for s in 0..4u32 {
            let ev = Event::zone_move(0, s, lib, Cause::Create)
                .with_b((100 + s) | (1u32 << 24));
            em(&mut g, &mut d, ev, &[]);
        }
        let pub_obj = em(
            &mut g,
            &mut d,
            Event::zone_move(0, 20, bf, Cause::Create).with_b(500),
            &[],
        );
        let old_ref = ObjRef {
            slot: x_slot as u16,
            incarnation: 16,
        }
        .to_u32();
        zone::set_bit(&mut g.links_free, 0, false);
        g.links[0].owner = pub_obj;
        g.links[0].link = 0x0001;
        g.links[0].value = link_tag(old_ref);
        g
    };

    let (ga, gb) = (build(0), build(3));
    assert_eq!(ga.links[0].value, 0, "slot 0 inc 16 packs to link tag 0");
    let want_tag = (STAND_IN_BASE & 0x0FFF) | (1 << 12);

    for seat in 0..N as u8 {
        let ba = seat_blob(&ga, seat);
        let bb = seat_blob(&gb, seat);
        assert_eq!(
            ba, bb,
            "seat {seat}: slot 0 inc 16 link tag 0 must not diverge from slot 3"
        );
        let mut da = Box::new(St::EMPTY);
        da.decode(&ba).unwrap();
        assert_eq!(da.links[0].value, want_tag, "seat {seat}: tag mapped to stand-in");
        assert_eq!(seat_blob(&da, seat), ba, "seat {seat}: idempotent");
    }
}

/// CR 400.7, 607.2a: when multiple prior incarnations of the same hidden-pile slot
/// exist and two share the same low 4 bits (e.g. inc 1 and inc 17), a 16-bit link tag
/// must resolve to the latest incarnation (inc 17), matching the engine's tag reader,
/// regardless of encounter order.
#[test]
fn link_tag_collision_mod16_resolves_to_latest_incarnation() {
    use gx_blob::canon::link_tag;
    use gx_state::store::ObjRef;

    for reversed in [false, true] {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(10));
        let mut d = Box::new(Dv::ZERO);
        let lib = pack_dest(zone::library(1), Pos::Bottom);
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        for s in 0..4u32 {
            let ev = Event::zone_move(0, s, lib, Cause::Create)
                .with_b((100 + s) | (1u32 << 24));
            em(&mut g, &mut d, ev, &[]);
        }
        let pub_obj = em(
            &mut g,
            &mut d,
            Event::zone_move(0, 20, bf, Cause::Create).with_b(500),
            &[],
        );
        let inc1 = ObjRef {
            slot: 2,
            incarnation: 1,
        }
        .to_u32();
        let inc3 = ObjRef {
            slot: 2,
            incarnation: 3,
        }
        .to_u32();
        let inc17 = ObjRef {
            slot: 2,
            incarnation: 17,
        }
        .to_u32();
        let refs = if reversed {
            [inc17, inc3, inc1]
        } else {
            [inc1, inc3, inc17]
        };
        for (i, r) in refs.into_iter().enumerate() {
            zone::set_bit(&mut g.lki_free, i, false);
            g.lki[i].old = r;
        }
        zone::set_bit(&mut g.links_free, 0, false);
        g.links[0].owner = pub_obj;
        g.links[0].link = 0x0001;
        g.links[0].value = link_tag(inc17);

        let b = seat_blob(&g, 0);
        let mut dec = Box::new(St::EMPTY);
        dec.decode(&b).unwrap();
        let r0 = ObjRef::from_u32(dec.lki[0].old);
        let r1 = ObjRef::from_u32(dec.lki[1].old);
        let r2 = ObjRef::from_u32(dec.lki[2].old);
        let latest = if reversed { r0 } else { r2 };
        let oldest = if reversed { r2 } else { r0 };
        let tag_slot = dec.links[0].value & 0x0FFF;

        assert_ne!(r0.slot, r1.slot, "inc1 and inc3 must get different stand-ins");
        assert_ne!(r0.slot, r2.slot, "inc1 and inc17 must get different stand-ins");
        assert_eq!(
            tag_slot, latest.slot,
            "reversed={reversed}: 16-bit tag must resolve to latest incarnation (inc17), not inc1 ({})",
            oldest.slot
        );
    }
}

/// CR 400.2, 607.2a (#7825): a non-public tag-valued link row whose owner is hidden from
/// the viewing seat is blanked to `0` by `blank_links_section`; `stand_in` and `renumber`
/// must keep it blank (`0`) whether slot 0 is hidden or public (twin stores byte-equal),
/// while a public owner's real tag `0` (slot 0, incarnation 16) is still rewritten.
#[test]
fn blanked_hidden_owner_link_zero_stays_blank_and_public_slot0_inc16_rewrites() {
    use gx_blob::canon::link_tag;
    use gx_state::store::ObjRef;
    const STAND_IN_BASE: u16 = gx_state::store::n8::S as u16;

    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    let lib = pack_dest(zone::library(1), Pos::Bottom);

    // Part 1 & 2: hidden owner with non-public tag-valued link (blanked to 0 by redact),
    // tested with slot 0 hidden AND with slot 0 public.
    for slot0_hidden in [false, true] {
        let build = |owner_slot: u32, raw_value: u16| {
            let mut g = Box::new(St::EMPTY);
            g.set_rng(&Xoshiro256::from_seed(11));
            let mut d = Box::new(Dv::ZERO);
            if slot0_hidden {
                for s in 0..4u32 {
                    let ev = Event::zone_move(0, s, lib, Cause::Create)
                        .with_b((100 + s) | (1u32 << 24));
                    em(&mut g, &mut d, ev, &[]);
                }
                em(
                    &mut g,
                    &mut d,
                    Event::zone_move(0, 10, bf, Cause::Create).with_b(500),
                    &[],
                );
            } else {
                em(
                    &mut g,
                    &mut d,
                    Event::zone_move(0, 0, bf, Cause::Create).with_b(500),
                    &[],
                );
                g.slots[0].incarnation = 16;
                for s in 1..5u32 {
                    let ev = Event::zone_move(0, s, lib, Cause::Create)
                        .with_b((100 + s) | (1u32 << 24));
                    em(&mut g, &mut d, ev, &[]);
                }
            }
            let owner_ref = ObjRef {
                slot: owner_slot as u16,
                incarnation: g.slots[owner_slot as usize].incarnation,
            }
            .to_u32();
            zone::set_bit(&mut g.links_free, 0, false);
            g.links[0].owner = owner_ref;
            g.links[0].link = 0x0001;
            g.links[0].value = raw_value;
            g
        };
        let (s_a, s_b) = if slot0_hidden { (0, 2) } else { (1, 3) };
        let ga = build(s_a, 0x1234);
        let gb = build(s_b, 0x5678);

        let ba = seat_blob(&ga, 0);
        let bb = seat_blob(&gb, 0);
        assert_eq!(
            ba, bb,
            "slot0_hidden={slot0_hidden}: twin copies with blanked hidden-owner link must be byte-equal"
        );
        let mut da = Box::new(St::EMPTY);
        da.decode(&ba).unwrap();
        assert_eq!(
            da.links[0].value, 0,
            "slot0_hidden={slot0_hidden}: blanked hidden-owner link value must stay 0"
        );
        assert_eq!(seat_blob(&da, 0), ba, "slot0_hidden={slot0_hidden}: idempotent");
    }

    // Part 3: public owner with a real tag on slot 0 incarnation 16 (raw value 0) still rewrites
    // both when slot 0 is hidden (to stand-in) and when slot 0 is public (to renumbered inc).
    for slot0_hidden in [false, true] {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(12));
        let mut d = Box::new(Dv::ZERO);
        if slot0_hidden {
            em(
                &mut g,
                &mut d,
                Event::zone_move(0, 0, lib, Cause::Create).with_b(100 | (1u32 << 24)),
                &[],
            );
        } else {
            em(
                &mut g,
                &mut d,
                Event::zone_move(0, 0, bf, Cause::Create).with_b(100),
                &[],
            );
            g.slots[0].incarnation = 16;
        }
        let pub_owner = em(
            &mut g,
            &mut d,
            Event::zone_move(0, 10, bf, Cause::Create).with_b(500),
            &[],
        );
        let tagged = ObjRef {
            slot: 0,
            incarnation: 16,
        }
        .to_u32();
        zone::set_bit(&mut g.links_free, 0, false);
        g.links[0].owner = pub_owner;
        g.links[0].link = 0x0001;
        g.links[0].value = link_tag(tagged);
        assert_eq!(g.links[0].value, 0);

        let b = seat_blob(&g, 0);
        let mut dec = Box::new(St::EMPTY);
        dec.decode(&b).unwrap();
        let want = if slot0_hidden {
            (STAND_IN_BASE & 0x0FFF) | (1 << 12)
        } else {
            (dec.slots[0].incarnation & 0x000F) << 12
        };
        assert_eq!(
            dec.links[0].value, want,
            "slot0_hidden={slot0_hidden}: public owner's tag 0 (slot 0 inc 16) must rewrite"
        );
        assert_eq!(seat_blob(&dec, 0), b, "slot0_hidden={slot0_hidden}: idempotent");
    }
}

/// CR 800.4a, 406.3 (#7825): a card of p2's library lies face down, nobody is shown which, and then p2 leaves. The
/// rows that named it stay. p1, who saw the slots of both cards while they were on the battlefield, gets the same
/// copy whichever of the two it was.
#[test]
fn rows_about_a_departed_players_cards_name_no_slot_of_theirs() {
    use gx_blob::canon::link_tag;

    let build = |which: usize| {
        let (mut g, mut d, [a, b, _c]) = known_library_board();
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        let lib = pack_dest(zone::library(1), Pos::Bottom);
        let exile = pack_dest(zone::exile(N), Pos::Bottom);
        let pub_obj = em(&mut g, &mut d, Event::zone_move(0, 20, bf, Cause::Create).with_b(500), &[]);
        // Both are seen on the battlefield and go back into the library.
        for si in [a, b] {
            let o = g.obj(si).unwrap().to_u32();
            let o = em(&mut g, &mut d, Event::zone_move(1, o, bf, Cause::Effect), &[]);
            em(&mut g, &mut d, Event::zone_move(2, o, lib, Cause::Effect), &[]);
        }
        let o = g.obj([a, b][which]).unwrap().to_u32();
        let down = em(&mut g, &mut d, Event::zone_move(3, o, exile, Cause::Effect), &[]);
        em(&mut g, &mut d, Event::new(K::Conceal, 3).with_a(down).with_b(0xF), &[]);
        zone::set_bit(&mut g.links_free, 0, false);
        (g.links[0].owner, g.links[0].link, g.links[0].value) = (pub_obj, 0x0001, link_tag(down));
        zone::set_bit(&mut g.delayed_free, 0, false);
        (g.delayed[0].source, g.delayed[0].named) = (pub_obj, down);
        (g, d, down)
    };
    let ((mut ga, mut da, _), (mut gb, mut db, _)) = (build(0), build(1));
    assert_eq!(seat_blob(&ga, 0), seat_blob(&gb, 0), "while p2 is in the game");
    for (g, d) in [(&mut ga, &mut da), (&mut gb, &mut db)] {
        em(g, d, Event::new(K::SeatLeaves, 4).with_b(1 << 1), &[]);
        let theirs: Vec<u16> = (0..20).filter(|&s| g.slots[s].zone != zone::NONE).map(|s| s as u16).collect();
        for si in theirs {
            let o = g.obj(si).unwrap().to_u32();
            let gone = pack_dest(zone::NONE, Pos::Top);
            em(g, d, Event::zone_move(4, o, gone, Cause::Cease), &[]);
        }
    }
    let (ba, bb) = (seat_blob(&ga, 0), seat_blob(&gb, 0));
    assert_eq!(ba, bb, "after p2 has left");
    let mut back = Box::new(St::EMPTY);
    back.decode(&ba).unwrap();
    assert_eq!(back.delayed[0].named, back.links[0].value as u32 & 0x0FFF | 1 << 16, "one name in both rows");
    assert_eq!(seat_blob(&back, 0), ba, "a copy of a copy");
}
