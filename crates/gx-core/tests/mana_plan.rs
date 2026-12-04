//! `mana::plan` is an exact matching (CR 601.2g, 601.2h, 107.4h; 05
//! "Payable"; REVIEW-main-1b83484 F12): it never rejects a pool that can
//! pay, whatever the cell order, and the units it takes pay every pip.

gx_alloc::install!();

use gx_core::mana::{owed, plan};
use gx_prog::spell::{GENERIC, Pips, SNOW};
use gx_state::event::mana;

const W: u8 = 0;
const G: u8 = 4;

fn cells(units: &[(u8, u8, u8, u8)]) -> [u32; mana::CELLS] {
    let mut c = [0u32; mana::CELLS];
    for (i, &(class, ty, attr, n)) in units.iter().enumerate() {
        c[i] = mana::word(mana::key(class, ty, attr), n);
    }
    c
}

/// A white snow unit first and a plain white unit second pay `{W}{S}`:
/// the snow unit must go to `{S}`.
#[test]
fn snow_unit_is_kept_for_the_snow_pip() {
    let pool = cells(&[
        (0, W, mana::SNOW | mana::GENERIC, 1),
        (0, W, mana::GENERIC, 1),
    ]);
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
    let pool = cells(&[(0, W, mana::GENERIC, 1), (0, W, 0, 1)]);
    let mut pips: Pips = [0; 8];
    pips[W as usize] = 1;
    pips[GENERIC] = 1;
    let t = plan(&pool, &pips, 0);
    assert_eq!(t.map(|t| (t[0], t[1])), Some((1, 1)));
}

/// More pips than units is refused.
#[test]
fn short_pool_is_refused() {
    let pool = cells(&[(0, W, mana::GENERIC, 1)]);
    let mut pips: Pips = [0; 8];
    pips[W as usize] = 1;
    pips[GENERIC] = 1;
    assert_eq!(plan(&pool, &pips, 0), None);
}

/// `owed` is what no payment from the pool covers (the CR 601.2g window's
/// readout): nothing when `plan` pays; else, with coloured pips matched
/// first, the coloured pip the pool lacks and the generic left over.
#[test]
fn owed_is_what_the_pool_leaves() {
    const U: usize = 1;
    let pool = cells(&[(0, G, mana::GENERIC, 2)]);
    let mut pips: Pips = [0; 8];
    pips[G as usize] = 1;
    pips[U] = 1;
    pips[GENERIC] = 2;
    let armed = gx_alloc::check::arm();
    let left = owed(&pool, &pips, 0);
    assert_eq!(armed.disarm(), 0);
    let mut want: Pips = [0; 8];
    want[U] = 1;
    want[GENERIC] = 1;
    assert_eq!(left, want);
    pips[U] = 0;
    pips[GENERIC] = 1;
    assert!(plan(&pool, &pips, 0).is_some());
    assert_eq!(owed(&pool, &pips, 0), [0; 8]);
}

/// A `{G}` in cell 0 and a creature-only `{G}` (class 1) in cell 1, both
/// admitted, pay `{G}` from cell 1: the restricted unit can pay fewer later
/// costs, so a canonical payment spends it first (CR 106.6).
#[test]
fn a_restricted_unit_is_spent_before_an_unrestricted_one() {
    let pool = cells(&[(0, G, mana::GENERIC, 1), (1, G, mana::GENERIC, 1)]);
    let mut pips: Pips = [0; 8];
    pips[G as usize] = 1;
    let t = plan(&pool, &pips, 1 << 1);
    assert_eq!(t.map(|t| (t[0], t[1])), Some((0, 1)));
}

/// The same pool with `admit = 0`: the class-1 unit is not admitted, so the
/// unrestricted one pays and the preference never admits a class the cost
/// does not (CR 106.6).
#[test]
fn an_unadmitted_restricted_unit_is_still_not_spent() {
    let pool = cells(&[(0, G, mana::GENERIC, 1), (1, G, mana::GENERIC, 1)]);
    let mut pips: Pips = [0; 8];
    pips[G as usize] = 1;
    let t = plan(&pool, &pips, 0);
    assert_eq!(t.map(|t| (t[0], t[1])), Some((1, 0)));
}
