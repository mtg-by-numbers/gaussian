//! `mana::plan` is an exact matching (CR 601.2g, 601.2h, 107.4h; 05
//! "Payable"; REVIEW-main-1b83484 F12): it never rejects a pool that can
//! pay, whatever the cell order, and the units it takes pay every pip.

gx_alloc::install!();

use gx_core::mana::plan;
use gx_prog::spell::{GENERIC, Pips, SNOW};
use gx_state::event::mana;

const W: u8 = 0;

fn cells(units: &[(u8, u8, u8)]) -> [u32; mana::CELLS] {
    let mut c = [0u32; mana::CELLS];
    for (i, &(ty, attr, n)) in units.iter().enumerate() {
        c[i] = mana::word(mana::key(0, ty, attr), n);
    }
    c
}

/// A white snow unit first and a plain white unit second pay `{W}{S}`:
/// the snow unit must go to `{S}`.
#[test]
fn snow_unit_is_kept_for_the_snow_pip() {
    let pool = cells(&[(W, mana::SNOW | mana::GENERIC, 1), (W, mana::GENERIC, 1)]);
    let mut pips: Pips = [0; 8];
    pips[W as usize] = 1;
    pips[SNOW] = 1;
    let armed = gx_alloc::check::arm();
    let t = plan(&pool, &pips, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(t.map(|t| (t[0], t[1])), Some((1, 1)));
}

/// A white unit that cannot pay generic first and a generic-able white unit
/// second pay `{1}{W}`: the first takes `{W}`.
#[test]
fn restricted_generic_unit_pays_the_coloured_pip() {
    let pool = cells(&[(W, mana::GENERIC, 1), (W, 0, 1)]);
    let mut pips: Pips = [0; 8];
    pips[W as usize] = 1;
    pips[GENERIC] = 1;
    let t = plan(&pool, &pips, 0);
    assert_eq!(t.map(|t| (t[0], t[1])), Some((1, 1)));
}

/// More pips than units is refused.
#[test]
fn short_pool_is_refused() {
    let pool = cells(&[(W, mana::GENERIC, 1)]);
    let mut pips: Pips = [0; 8];
    pips[W as usize] = 1;
    pips[GENERIC] = 1;
    assert_eq!(plan(&pool, &pips, 0), None);
}
