//! The per-defender attacker tiers and block tests (AR2, AR3, AR4, AR5, AR7),
//! split out of [`super`] (`attack.rs`). Design: `docs/hld/00-overview.md`
//! (module map row `gx-policy`).

use gx_encode::SeatView;
use gx_view::chars::kw;

use super::combat;
use crate::hbot::board::{Board, CREATURES, Creature};

/// AR5's, AR7's, AR2's and AR3's tier for attacker `a` against `def`: 4 when
/// the swing closes the commander clock, 3 when it is lethal, 2 when nothing
/// can block it, 1 when a block trades even or worse, 0 when it is vetoed.
pub(super) fn tier(v: &SeatView<'_>, b: &Board, a: &Creature, def: u8) -> i32 {
    let f = v.seat_facts(def);
    if combat::closes_clock(a, &f) {
        return 4;
    }
    let p = combat::power(a);
    if p > 0 && p >= f.life {
        return 3;
    }
    block_risk(b, a, def)
}

/// gorge's `blockRisk`: 2 when nothing of `def`'s can block `a`, 0 when the
/// cheapest block kills it for less than it is worth (AR3), else 1.
fn block_risk(b: &Board, a: &Creature, def: u8) -> i32 {
    let mut n = 0usize;
    for bl in &b.cre[..b.n_cre] {
        if bl.controller == def && combat::can_block(a, bl) {
            n += 1;
        }
    }
    if n == 0 || (combat::has(a, kw::MENACE) && n < 2) {
        return 2;
    }
    let mut team = [Creature::default(); CREATURES];
    let mut tn = 0usize;
    for bl in &b.cre[..b.n_cre] {
        if bl.controller == def && tn < CREATURES {
            team[tn] = *bl;
            tn += 1;
        }
    }
    match combat::kill_block_cost(&team[..tn], a) {
        Some(cost) if cost < combat::worth(a) => 0,
        _ => 1,
    }
}

/// Whether any live opponent has a creature that can block `a` (AR4's
/// "blockable" test; two are needed against menace, CR 702.110b).
pub(super) fn blockable_by_any_opponent(v: &SeatView<'_>, b: &Board, a: &Creature) -> bool {
    for def in 1..v.seats() as u8 {
        if v.seat_facts(def).left {
            continue;
        }
        let mut n = 0usize;
        for bl in &b.cre[..b.n_cre] {
            if bl.controller == def && combat::can_block(a, bl) {
                n += 1;
            }
        }
        if n > 0 && (!combat::has(a, kw::MENACE) || n >= 2) {
            return true;
        }
    }
    false
}
