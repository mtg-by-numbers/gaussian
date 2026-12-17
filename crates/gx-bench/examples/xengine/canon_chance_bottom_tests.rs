//! Tests of the bottom records of the chance log (`BottomRec`, CR 401.4) and
//! of the picks that order them.

use super::*;

fn pick_ev(seat: u8, bound: u32, x: u32) -> Event {
    Event::chance(0, Purpose::Pick, bound, x, gx_state::event::SourceFlag::Rng).with_seat(seat)
}

fn bottom_ev(seat: u8) -> Event {
    Event::new(EventKind::LibraryRandomBottom, 0).with_seat(seat)
}

#[test]
fn a_random_bottom_order_is_shared_with_the_library_it_began_from() {
    // Cards 10..14 are the effect's; the picks leave 12, 11, 10, 13.
    let mut l = ChanceLog::default();
    l.set_baseline(vec![vec![10, 11, 12, 13, 14]]);
    for (bound, x) in [(4, 2), (3, 1), (2, 0)] {
        l.append(&pick_ev(0, bound, x));
    }
    assert_eq!((l.chances(), l.explained()), (3, 0));
    let ev = bottom_ev(0);
    l.stage(&ev, &[4, 12, 11, 10, 13]);
    l.append(&ev);
    assert_eq!((l.chances(), l.bottoms(), l.explained()), (0, 1, 3));
    assert!(l.take_shuffles().is_empty());
    let got = l.take_bottoms();
    assert_eq!(
        got,
        vec![BottomRec {
            seat: 0,
            order: vec![12, 11, 10, 13],
            before: vec![10, 11, 12, 13],
        }]
    );
    assert_eq!(l.followed(), &[vec![14, 12, 11, 10, 13]]);
    assert_eq!(
        r_bottom_line(7, 3, &got[0], &[30, 31, 32, 33]).as_deref(),
        Some("R\t7\t3\t0\t4\t2,1,0,3\t30,31,32,33\tb")
    );
    assert_eq!(r_bottom_line(7, 3, &got[0], &[30, 31]), None);
}

#[test]
fn picks_that_do_not_make_a_bottom_order_stay_unshared() {
    // A pick for another seat, or at the wrong bound, is not the effect's.
    let mut l = ChanceLog::default();
    l.append(&pick_ev(1, 2, 0));
    let ev = bottom_ev(0);
    l.stage(&ev, &[2, 5, 6]);
    l.append(&ev);
    assert_eq!((l.chances(), l.bottoms(), l.explained()), (1, 0, 0));
    assert!(l.take_bottoms().is_empty());
    // Rolling back the bottom row leaves the picks counted.
    let mut l = ChanceLog::default();
    let m = l.mark();
    l.append(&pick_ev(0, 2, 1));
    let ev = bottom_ev(0);
    l.stage(&ev, &[2, 5, 6]);
    l.append(&ev);
    assert_eq!((l.chances(), l.bottoms()), (0, 1));
    l.restore(m).unwrap();
    assert_eq!((l.chances(), l.bottoms(), l.explained()), (0, 0, 0));
}

/// Cards exiled first and then put on the bottom in a random order (CR
/// 702.85a): the picks name no seat and each card has a move of its own.
#[test]
fn cards_from_outside_the_library_make_the_same_record() {
    let to_bottom = |slot: u16| {
        let o = ObjRef {
            slot,
            incarnation: 3,
        };
        let to = zone::pack_dest(zone::library(1), Pos::Bottom);
        Event::zone_move(0, o.to_u32(), to, zone::Cause::Effect)
    };
    let mut l = ChanceLog::default();
    l.set_baseline(vec![vec![1, 2], vec![14]]);
    for (bound, x) in [(4, 2), (3, 1), (2, 0)] {
        l.append(&pick_ev(15, bound, x));
    }
    for slot in [12, 11, 10] {
        l.append(&to_bottom(slot));
        assert_eq!((l.chances(), l.bottoms()), (3, 0), "one is still to come");
    }
    l.append(&to_bottom(13));
    assert_eq!((l.chances(), l.bottoms(), l.explained()), (0, 1, 3));
    assert!(l.take_shuffles().is_empty());
    let rec = BottomRec {
        seat: 1,
        order: vec![12, 11, 10, 13],
        before: vec![10, 11, 12, 13],
    };
    assert_eq!(l.take_bottoms(), vec![rec]);
    assert_eq!(l.followed(), &[vec![1, 2], vec![14, 12, 11, 10, 13]]);
    // A move with no picks before it is an order somebody chose.
    l.append(&to_bottom(12));
    l.append(&to_bottom(11));
    assert_eq!(l.bottoms(), 1);
}

/// A pick among one card is the same in every engine.
#[test]
fn a_pick_among_one_is_no_random_result() {
    let mut l = ChanceLog::default();
    l.append(&pick_ev(0, 1, 0));
    assert_eq!(l.chances(), 0);
    l.append(&pick_ev(0, 2, 0));
    assert_eq!(l.chances(), 1);
}

/// Each pick among one card still moves the generator once: the draw count the adapter checks against the
/// records takes it as explained, and a rolled-back one is not counted.
#[test]
fn a_pick_among_one_is_one_explained_draw() {
    let mut l = ChanceLog::default();
    l.append(&pick_ev(0, 1, 0));
    let m = l.mark();
    l.append(&pick_ev(0, 1, 0));
    assert_eq!((l.one_draws, l.explained()), (2, 0));
    l.restore(m).unwrap();
    assert_eq!(l.one_draws, 1);
    // Taking the flushed rows leaves the count: the generator's draws since the deal still include them.
    assert!(l.take_shuffles().is_empty());
    assert_eq!(l.one_draws, 1);
    l.clear();
    assert_eq!(l.one_draws, 0);
}
