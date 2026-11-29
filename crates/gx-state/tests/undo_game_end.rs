//! The `GameOver`, `Restart` and `EmptyPool` folds, and their rollback
//! under an undo mark (D6).
//!
//! Design: docs/hld/03-events-journal.md (kinds 28, 59, 60);
//! docs/hld/layouts/13-seat-header.toml (`winners`, `flags.game_over`);
//! docs/hld/layouts/01-seat.toml (`mana_pool`).

gx_alloc::install!();

use gx_state::event::verify::GAME_OVER;
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::n4;

type St = n4::Store;

fn ev(k: K) -> Event {
    Event::new(k, 1)
}

/// CR 104.2a: `GameOver` writes the winners and sets `game_over`; a second
/// `GameOver` is refused; CR 728 `Restart` clears both; a rollback restores
/// the header as it was.
#[test]
fn game_over_and_restart_write_the_header_and_roll_back() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    g.header.seat_fields[0] = 2;
    let before = g.header.seat_fields;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::GameOver).with_b(0b10), &[]).unwrap();
    assert_eq!(g.header.seat_fields[5], 0b10);
    assert_ne!(g.header.seat_fields[7] & GAME_OVER, 0);
    assert_eq!(
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::GameOver), &[]),
        Err(EmitError::BadOperand(K::GameOver)),
        "a game ends once"
    );
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::Restart), &[]).unwrap();
    assert_eq!(g.header.seat_fields[5], 0);
    assert_eq!(g.header.seat_fields[7] & GAME_OVER, 0);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::GameOver), &[]).unwrap();
    assert_eq!(
        g.header.seat_fields[5], 0,
        "CR 104.4a: a draw has no winners"
    );
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.header.seat_fields, before);
}

/// Winners past the game's seats are refused.
#[test]
fn game_over_winners_stay_inside_the_seats() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    assert_eq!(
        emit::<Undo, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &ev(K::GameOver).with_b(1 << 4),
            &[]
        ),
        Err(EmitError::BadOperand(K::GameOver))
    );
}

/// CR 500.4: `EmptyPool` empties the seat's mana pool; a rollback refills it.
#[test]
fn empty_pool_empties_and_rolls_back() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    g.seats[1].mana_pool[0] = 3;
    g.seats[1].mana_pool[63] = 9;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::EmptyPool).with_seat(1), &[]).unwrap();
    assert_eq!(g.seats[1].mana_pool, [0; 64]);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!((g.seats[1].mana_pool[0], g.seats[1].mana_pool[63]), (3, 9));
    assert_eq!(
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev(K::EmptyPool).with_seat(9), &[]),
        Err(EmitError::BadOperand(K::EmptyPool))
    );
}
