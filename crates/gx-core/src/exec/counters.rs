//! `gx-core::exec::counters`: the counter reader `COUNT_COUNTERS` and
//! `MOVE_COUNTERS` share over one slot (CR 122; [01](../../../../docs/hld/01-store-identity-zones.md)
//! "counter cells").
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue);
//! CR 107.2, 122.1. Counters of one kind live in one of three inline cells
//! (kind 8 bits, count 24) or in the counter spill pool, so a read walks the
//! cells this slot holds and stops at the first one of the kind. An ability
//! has no counters (122.1): `stack_source` marks a stack ability (a spell's
//! is 0), and a triggered ability keeps its event's amount in `counters_1`
//! (`08-triggers.md` "Event words"), so its cells are never counters.
//!
//! Cost: up to three cell compares, then the slot's spill chain.

use gx_state::event::EmitStore;
use gx_state::zone;

/// Counters of kind `id` on slot `si`: the inline cells, then the spill chain (01).
pub(super) fn counters_on<G: EmitStore + ?Sized>(g: &mut G, si: usize, id: u8) -> u32 {
    let r = g.regions();
    let Some(s) = r.slots.get(si) else {
        return 0;
    };
    // CR 122.1: a counter is put on a permanent, a player or a card, never on
    // an ability.
    if s.stack_source != 0 {
        return 0;
    }
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        if c != 0 && c & 0xff == id as u32 {
            return c >> 8;
        }
    }
    let (mut cell, mut steps) = (s.spill, 0);
    while cell != zone::END && steps < r.counter_spill.len() {
        let Some(&c) = r.counter_spill.get(cell as usize) else {
            break;
        };
        if c.cell != 0 && c.cell & 0xff == id as u32 {
            return c.cell >> 8;
        }
        cell = c.next;
        steps += 1;
    }
    0
}
