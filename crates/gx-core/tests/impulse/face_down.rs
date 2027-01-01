//! `IMPULSE_EXILE` face down (CR 406.3, 406.3a): the card is known
//! to the one seat that may look at it and play it, and what every other seat
//! reads and is offered is the same whatever the card is.

use super::*;

/// The window operand's face-down bit.
const DOWN: u16 = win_bits::FACE_DOWN.put(1);

/// Everything `seat` may read of the game and every play it is offered, in
/// its main phase or not: the slots and links as the seat view redacts them, and
/// its cast and land-play codes.
fn observed(w: &mut World, seat: u8) -> (String, Vec<u32>, Vec<u32>) {
    let mut slots = w.g.slots;
    let mut links = w.g.links;
    gx_view::seat_view::redact_slots(&mut slots, seat, 4);
    gx_view::seat_view::redact_links(&mut links, (&w.g.slots, &w.g.seat_facts), seat, 4);
    let seen = format!("{slots:?} {links:?}");
    (seen, w.casts(seat), w.lands(seat))
}

/// CR 406.3: the op exiles the card face down and one seat may look at it, the
/// one that may play it. For two games that differ in that card alone, what the
/// card's owner and the two other seats may read, and what they are offered, is
/// equal; what the one seat reads and is offered is not.
#[test]
fn a_face_down_held_card_is_shown_to_its_player_alone() {
    for seat in 0..4 {
        let seen = [FLASH, GREEN, STUB_LAND].map(|card| {
            let mut w = World::new();
            w.main1();
            let o = w.on_top(3, card);
            w.held(1, 3, 1, HELD_ANY | DOWN);
            let s = w.g.slots[usize::from(o.slot)];
            assert_ne!(s.status & zone::status::FACE_DOWN, 0);
            assert_eq!((s.zone, s.known), (zone::exile(4), 1 << 1), "seat 1 alone");
            w.mana(seat, 3);
            observed(&mut w, seat)
        });
        let same = seen[0] == seen[1] && seen[1] == seen[2];
        assert_eq!(same, seat != 1, "seat {seat}");
        assert_eq!(seen[0].1.is_empty(), seat != 1, "seat {seat} is offered the cast");
    }
}

/// CR 406.3: a player's own card exiled this way stays known to that player and
/// to no other, with no row more than the turn face down.
#[test]
fn a_face_down_held_card_of_its_own_player() {
    let mut w = World::new();
    let o = w.on_top(1, FLASH);
    w.held(1, 1, 1, HELD | DOWN);
    assert_eq!(w.g.slots[usize::from(o.slot)].known, 1 << 1);
}

/// CR 406.3a: the card is turned face up just before it is cast, so every seat
/// knows the spell; the cast spends mana of any type.
#[test]
fn a_face_down_held_card_is_turned_up_to_be_cast() {
    let mut w = World::new();
    w.main1();
    let o = w.on_top(3, GREEN);
    w.held(1, 3, 1, HELD_ANY | DOWN);
    w.mana(1, 3);
    let face = cast::operand(o.slot, 3, EXILE_PERMIT);
    assert_eq!(w.casts(1), [code(class::CAST, face)]);
    w.with(|cx| {
        cast::begin(cx, 1, face).unwrap();
        while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
            assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
        }
    });
    let s = &w.g.slots[usize::from(o.slot)];
    assert_eq!((s.zone, s.controller(), s.owner()), (zone::stack(4), 1, 3));
    assert_eq!(s.status & zone::status::FACE_DOWN, 0);
    assert_eq!(s.known, 0b1111, "a spell on the stack is public");
}

/// CR 121.6a: an empty library exiles nothing. A bit above the window's fields, and a permission the
/// routine does not have, are refused by name.
#[test]
fn a_window_that_names_nothing_is_refused() {
    let mut w = World::new();
    w.held(1, 3, 99, HELD);
    let exiled = w.g.zones[usize::from(zone::exile(4))].len;
    w.held(1, 3, 1, HELD | DOWN);
    assert_eq!(w.g.zones[usize::from(zone::exile(4))].len, exiled);
    let none = win_bits::PERMIT.put(permit::ROWS.len() as u16);
    for window in [none, HELD | 1 << gx_prog::spell::impulse_bits::WINDOW_END] {
        let r = w.try_impulse(1, 1, window);
        assert!(matches!(r, Err(ExecError::Operand { .. })), "{window}");
    }
}

#[path = "foretold.rs"]
mod foretold;
