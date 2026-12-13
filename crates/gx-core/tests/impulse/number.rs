//! `IMPULSE_EXILE` with a computed number (CR 107.1b, 406.1).

use super::*;

/// CR 107.1b: a count below zero (a power of -1) is zero cards, never the
/// whole library.
#[test]
fn a_negative_count_exiles_nothing() {
    let mut w = World::new();
    for _ in 0..3 {
        w.on_top(1, BEAR);
    }
    let lib = |w: &World| w.g.zones[usize::from(zone::library(1))].len;
    let before = lib(&w);
    w.run_op(1, "LOAD r0, #0\nSUB r0, r0, #1\nIMPULSE_EXILE ctx.controller, r0, #0")
        .expect("runs");
    assert_eq!(lib(&w), before, "no card leaves the library");
    assert_eq!(w.rows(), 0);
}
