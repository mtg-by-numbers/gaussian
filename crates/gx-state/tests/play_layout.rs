//! The play layout (D30; docs/hld/13-multiplayer.md "Two-seat build"): four seats by default, two
//! under the Cargo feature `two-seat`, and the store, fork and scratch modules of one layout.

gx_alloc::install!();

use gx_state::play::{fork, scratch, store};

/// The default build seats four; the two-seat build (`--features two-seat`) seats two.
#[test]
fn the_play_layout_seats_four_by_default() {
    let seats = if cfg!(feature = "two-seat") { 2 } else { 4 };
    assert_eq!(store::N, seats);
    assert_eq!(store::S, gx_state::store::SLOTS_PER_SEAT * seats);
    assert_eq!(scratch::S, store::S);
}

/// The fork is the play store's own: a fork of a written store equals it.
#[test]
fn the_play_fork_copies_the_play_store() {
    let mut g = Box::new(store::Store::EMPTY);
    g.seats[store::N - 1].life = 17;
    let d = Box::new(store::Derived::ZERO);
    let (mut to_g, mut to_d) = (Box::new(store::Store::EMPTY), Box::new(store::Derived::ZERO));
    fork::fork(&g, &d, &mut to_g, &mut to_d);
    assert_eq!(to_g.seats[store::N - 1].life, 17);
    assert!(to_g == g && to_d == d);
}
