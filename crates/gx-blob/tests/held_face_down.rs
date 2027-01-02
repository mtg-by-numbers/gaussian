//! A card exiled face down that one seat may look at (CR 406.3), in the seat
//! blobs: the rows `IMPULSE_EXILE` stages (the move, `TurnFaceDown`, `Conceal` of
//! the owner, `LookAt` for the player who may play it, the held mark) are folded
//! for two games that differ in that one card alone. Every other seat, the card's
//! owner first, gets the same blob byte for byte from both; the one seat does not. The same for a
//! card cast face down (CR 708.5).

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::redact::{Room, redact};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = 4;

/// Who owns the card and who may look at it.
const OWNER: u8 = 3;
const PLAYER: u8 = 1;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> u32 {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
        .unwrap()
        .to_u32()
}

/// Seat 3's `card`, from its library to exile, face down; `conceal` is the
/// engine's own row order, without it the owner still knows the card.
fn game(card: u32, conceal: bool) -> Box<St> {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for slot in 0..4 {
        let lib = pack_dest(zone::library(usize::from(OWNER)), Pos::Bottom);
        let id = if slot == 0 { card } else { 50 };
        let ev = Event::zone_move(0, slot, lib, Cause::Create);
        em(&mut g, &mut d, ev.with_b(id | u32::from(OWNER) << 24));
    }
    let o = g.obj(0).unwrap().to_u32();
    let exile = pack_dest(zone::exile(N), Pos::Top);
    let a = em(&mut g, &mut d, Event::zone_move(0, o, exile, Cause::Effect));
    em(&mut g, &mut d, Event::new(K::TurnFaceDown, 0).with_a(a));
    let seat = |k: K, s: u8| Event::new(k, 0).with_a(a).with_b(1 << s);
    if conceal {
        em(&mut g, &mut d, seat(K::Conceal, OWNER));
    }
    em(&mut g, &mut d, seat(K::LookAt, PLAYER));
    let held = 0x7F58 | (u32::from(PLAYER) | 1 << 3) << 16;
    em(&mut g, &mut d, Event::new(K::LinkSet, 0).with_a(a).with_b(held));
    g
}

/// `g` as `seat` gets it.
fn seat_blob(g: &St, seat: u8) -> Vec<u8> {
    let mut blob = vec![0u8; St::BYTES];
    let mut out = vec![0u8; St::BYTES];
    let end = g.encode(&mut blob).unwrap();
    let k = redact(&blob[..end], seat, &mut Box::new(Room::<St>::ZERO), &mut out).unwrap();
    out.truncate(k);
    out
}

/// CR 406.3: the card's owner exiled it unseen and may not look at it, nor may a
/// third player; the player who may play it does.
#[test]
fn only_the_seat_that_may_look_gets_another_blob() {
    let (a, b) = (game(41, true), game(42, true));
    for seat in 0..N as u8 {
        let (x, y) = (seat_blob(&a, seat), seat_blob(&b, seat));
        assert_eq!(x == y, seat != PLAYER, "seat {seat}");
        let mut back = Box::new(St::EMPTY);
        back.decode(&x).unwrap();
        let want = if seat == PLAYER { 41 } else { 0 };
        // A seat it is hidden from finds it under the last number of its owner's hidden cards.
        let at = if seat == PLAYER { 0 } else { 3 };
        assert_eq!(back.slots[at].card, want, "seat {seat}");
        assert_ne!(back.slots[at].status & zone::status::FACE_DOWN, 0, "public");
    }
}

/// The control: the same rows without the `Conceal` show the card to its owner,
/// and the comparison above sees it.
#[test]
fn without_the_conceal_the_owner_would_know() {
    let (a, b) = (game(41, false), game(42, false));
    assert_ne!(seat_blob(&a, OWNER), seat_blob(&b, OWNER));
    assert_eq!(seat_blob(&a, 0), seat_blob(&b, 0));
}

/// CR 708.5: two games in which seat 3 casts another card face down look alike to every other
/// seat, on the stack and once it has resolved, and a saved game keeps who knows it.
#[test]
fn a_face_down_cast_looks_the_same_to_every_other_seat() {
    use gx_state::event::emit::cast_as;
    let cast = |card: u32, resolved: bool| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let hand = pack_dest(zone::hand(usize::from(OWNER)), Pos::Bottom);
        let ev = Event::zone_move(0, 0, hand, Cause::Create);
        em(&mut g, &mut d, ev.with_b(card | u32::from(OWNER) << 24));
        let push = Event::new(K::PushSpell, 0).with_seat(OWNER).with_b(card + 100).with_c(u32::from(cast_as::FACE_DOWN) << 8);
        let card = g.obj(0).unwrap().to_u32();
        let o = em(&mut g, &mut d, push.with_a(card));
        if resolved {
            let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
            em(&mut g, &mut d, Event::zone_move(0, o, bf, Cause::Resolve));
        }
        g
    };
    for resolved in [false, true] {
        let (a, b) = (cast(41, resolved), cast(42, resolved));
        for seat in 0..N as u8 {
            let same = seat_blob(&a, seat) == seat_blob(&b, seat);
            assert_eq!(same, seat != OWNER, "seat {seat}, resolved {resolved}");
        }
        let mut blob = vec![0u8; St::BYTES];
        let end = a.encode(&mut blob).unwrap();
        let mut back = Box::new(St::EMPTY);
        back.decode(&blob[..end]).unwrap();
        assert_eq!(back.slots[0].known, 1 << OWNER);
    }
}

/// CR 707.2, 708.2, 708.5: a copy of a face-down spell has the listed characteristics alone, and
/// nobody but the players who may look at the original learns which card it is: the third
/// player's blob is the same whatever the card.
#[test]
fn a_copy_of_a_face_down_spell_does_not_name_the_card() {
    use gx_state::event::emit::cast_as;
    let copied = |card: u32, resolved: bool| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let hand = pack_dest(zone::hand(usize::from(OWNER)), Pos::Bottom);
        let ev = Event::zone_move(0, 0, hand, Cause::Create);
        em(&mut g, &mut d, ev.with_b(card | u32::from(OWNER) << 24));
        let held = g.obj(0).unwrap().to_u32();
        let push = Event::new(K::PushSpell, 0).with_seat(OWNER).with_b(card + 100);
        let push = push.with_c(u32::from(cast_as::FACE_DOWN) << 8);
        let o = em(&mut g, &mut d, push.with_a(held));
        let copy = Event::new(K::CopyStack, 0).with_seat(PLAYER);
        let c = em(&mut g, &mut d, copy.with_a(1).with_b(o));
        if resolved {
            let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
            em(&mut g, &mut d, Event::zone_move(0, c, bf, Cause::Resolve));
        }
        g
    };
    for resolved in [false, true] {
        let (a, b) = (copied(41, resolved), copied(42, resolved));
        for seat in 0..N as u8 {
            let same = seat_blob(&a, seat) == seat_blob(&b, seat);
            assert_eq!(same, seat != OWNER, "seat {seat}, resolved {resolved}");
        }
    }
}

/// CR 708.5, 731.2e: a card merged over or under a face-down creature leaves that creature's card for its
/// controller alone to look at, though it is but a part of the permanent.
#[test]
fn a_face_down_card_of_a_merged_permanent_is_not_named() {
    use gx_state::event::emit::face_change;
    use gx_state::event::emit::pile::{merge_operand, pack_comp};
    let merged = |card: u32, over: bool| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(0, 0, bf, Cause::Create);
        em(&mut g, &mut d, ev.with_b(card | u32::from(OWNER) << 24));
        let o = g.obj(0).unwrap().to_u32();
        em(&mut g, &mut d, Event::new(K::TurnFaceDown, 0).with_a(o));
        let join = Event::new(K::SetFace, 0).with_a(o).with_b(pack_comp(60, 0, OWNER, 0));
        let join = join.with_c(merge_operand(over, 0, 0));
        em(&mut g, &mut d, join.with_cause(face_change::MERGE));
        assert_ne!(g.slots[0].pile, 0);
        g
    };
    for over in [false, true] {
        let (a, b) = (merged(41, over), merged(42, over));
        for seat in 0..N as u8 {
            let same = seat_blob(&a, seat) == seat_blob(&b, seat);
            assert_eq!(same, seat != OWNER, "seat {seat}, over {over}");
        }
    }
}
