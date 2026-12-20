//! Battle protector SBA checks (CR 310.9, 310.11, 310.12a, 704.5x, 704.5y).

use super::{Facts, Field, Layout, Program, View, obj, obj_bits, on_battlefield, put_slot};
use crate::chars;
use crate::derive::seat_bit;
use gx_state::event::emit::protector_of;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;

/// Whether the object represented by `e` currently has the Siege battle
/// subtype (CR 310.12, layer 4 aware). Costs one compare when the program
/// defines no Siege subtype.
#[inline]
pub fn is_siege(prog: &dyn Program, e: &ChEntry) -> bool {
    let siege = prog.siege_subtype();
    siege != 0
        && chars::subtypes(prog, e).contains(&siege)
        // Engine point `siege-subtype-ignored` (CR 310.12): wrong, no battle is a Siege.
        && !gx_state::mutant::on("siege-subtype-ignored")
}

/// Zero-defense SBA bit for a battlefield battle (CR 310.7, 310.8, 704.5v,
/// 704.5w): `SIEGE_DEFENSE` for a Siege, `DEFENSE` for any other battle.
#[inline]
pub(super) fn defense_bit(f: &Facts<'_>, prog: &dyn Program, s: &Slot, e: &ChEntry) -> u32 {
    // Engine point `battle-defense-not-counters` (CR 310.4c): wrong, the defense
    // counters on a battle are no defense, so it always reads as 0.
    if super::counters_of(f, s, super::counter::DEFENSE) != 0
        && !gx_state::mutant::on("battle-defense-not-counters")
    {
        return 0;
    }
    // Engine point (CR 704.5w): wrong, a battle that is not a Siege waits for
    // its own triggered abilities as a Siege does (CR 704.5v).
    if is_siege(prog, e) || gx_state::mutant::on("battle-held-like-siege") {
        1 << obj::SIEGE_DEFENSE
    } else if gx_state::mutant::on("battle-zero-defense-ignored") {
        // Engine point (CR 310.8): wrong, a non-Siege battle at 0 defense stays.
        0
    } else {
        1 << obj::DEFENSE
    }
}

/// Battle protector SBA bits (`PROTECTOR_NONE` or `PROTECTOR_ILLEGAL`) for a
/// battlefield battle `s` with characteristics `e` (CR 310.11, 704.5x, 704.5y).
/// Whether the battle is currently being attacked is checked by the `Sba`
/// frame at gather so `sba_cand` stays free of `COMBAT` dirtying.
#[inline]
pub(super) fn protector_bits(f: &Facts<'_>, prog: &dyn Program, s: &Slot, e: &ChEntry) -> u32 {
    let n = f.n_seats.min(f.n).min(8);
    let prot = protector_of(s.cmdr)
        .filter(|&p| usize::from(p) < n && f.left & seat_bit(usize::from(p)) == 0);
    match prot {
        None => 1 << obj::PROTECTOR_NONE,
        Some(p) => {
            let ctl = e.controller();
            // Engine point (CR 704.5y): wrong, any seat may protect a battle
            // that is not a Siege.
            let legal = if is_siege(prog, e) {
                p != ctl
            } else {
                p == ctl || gx_state::mutant::on("battle-protected-by-any-seat")
            };
            if legal {
                0
            } else {
                1 << obj::PROTECTOR_ILLEGAL
            }
        }
    }
}

/// Engine point (CR 310.9g): wrong, a permanent that is no longer a battle
/// has its protector checked as a non-Siege battle's.
#[inline]
pub(super) fn kept_protector_checked(s: &Slot) -> bool {
    gx_state::mutant::on("protector-needs-battle-type") && protector_of(s.cmdr).is_some()
}

/// When a seat's `SEAT_STATUS` changed and some seat has left, re-tests any
/// battlefield slot whose stored protector is in `f.left` (CR 310.11, 704.5x).
/// Keeps incremental refresh equal to a full recompute even on a bare
/// `SeatLeaves` emit.
pub(super) fn retest_departed(
    f: &Facts<'_>,
    sc: &mut [u8],
    v: &View<'_>,
    lay: Layout,
    prog: &dyn Program,
    live: &mut u32,
) -> u32 {
    if f.left == 0 {
        return 0;
    }
    let mut tested = 0u32;
    for si in Field::of(f).slots() {
        let Some(s) = f.slots.get(si) else {
            continue;
        };
        if on_battlefield(f, s)
            && protector_of(s.cmdr).is_some_and(|p| f.left & seat_bit(usize::from(p)) != 0)
        {
            let b = obj_bits(f, v, prog, si);
            put_slot(sc, lay, si, b, *live);
            *live |= b;
            tested += 1;
        }
    }
    tested
}
