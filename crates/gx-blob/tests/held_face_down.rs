//! A card exiled face down that one seat may look at (CR 406.3), in the seat
//! blobs: the rows `IMPULSE_EXILE` stages (the move, `TurnFaceDown`, `Conceal` of
//! the owner, `LookAt` for the player who may play it, the held mark) are folded
//! for two games that differ in that one card alone. Every other seat, the card's
//! owner first, gets the same blob byte for byte from both; the one seat does not.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::redact::{N4, redact};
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
    let held = 0x7F6F | (u32::from(PLAYER) | 1 << 4) << 16;
    em(&mut g, &mut d, Event::new(K::LinkSet, 0).with_a(a).with_b(held));
    g
}

/// `g` as `seat` gets it.
fn seat_blob(g: &St, seat: u8) -> Vec<u8> {
    let mut blob = vec![0u8; St::BYTES];
    let mut out = vec![0u8; St::BYTES];
    let end = g.encode(&mut blob).unwrap();
    let k = redact(&N4, &blob[..end], seat, &mut out).unwrap();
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
        assert_eq!(back.slots[0].card, want, "seat {seat}");
        assert_ne!(back.slots[0].status & zone::status::FACE_DOWN, 0, "public");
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
