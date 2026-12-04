//! `gx_core::mana::plan` over an empty pool: an exact `None` without the
//! matching (IL2; CR 601.2g, 601.2h, 107.4h).
//!
//! The shortcut in [`plan`] returns `None` for a non-zero cost whenever every
//! cell's count is zero. These tests pin that it returns exactly what the
//! matching returned there (`None`), that the zero cost still pays, and that a
//! pool holding one unit is not treated as empty.
//!
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_core::mana::plan;
use gx_prog::spell::Pips;
use gx_state::event::mana as cell;

/// A pool cell holding `n` units of white mana (type index 0) that can pay
/// generic pips.
fn white(n: u8) -> u32 {
    cell::word(cell::key(0, 0, cell::GENERIC), n)
}

#[test]
fn empty_pool_pays_no_non_zero_cost() {
    for i in 0..8 {
        for n in 1..=3u8 {
            let mut pips: Pips = [0; 8];
            pips[i] = n;
            for admit in [0u128, u128::MAX] {
                assert_eq!(
                    plan(&[0; cell::CELLS], &pips, admit),
                    None,
                    "pip {i} x{n}, admit {admit:#x}"
                );
            }
        }
    }
}

#[test]
fn empty_pool_still_pays_a_zero_cost() {
    assert_eq!(plan(&[0; cell::CELLS], &[0; 8], 0), Some([0; cell::CELLS]));
}

#[test]
fn one_white_unit_is_not_an_empty_pool() {
    let mut cells = [0u32; cell::CELLS];
    cells[0] = white(1);
    let mut w: Pips = [0; 8];
    w[0] = 1;
    let mut generic: Pips = [0; 8];
    generic[7] = 1;
    let mut u: Pips = [0; 8];
    u[1] = 1;
    assert_eq!(
        plan(&cells, &w, 0),
        Some([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!(
        plan(&cells, &generic, 0),
        Some([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!(plan(&cells, &u, 0), None);
}
