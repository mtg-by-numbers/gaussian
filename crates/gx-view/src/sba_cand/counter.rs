use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};

use crate::derive::Facts;

/// +1/+1 (CR 122.1a).
pub const PLUS_ONE: u8 = 1;
/// -1/-1 (CR 122.1a).
pub const MINUS_ONE: u8 = 2;
/// Loyalty (CR 306.5b).
pub const LOYALTY: u8 = 3;
/// Defense (CR 310.4c).
pub const DEFENSE: u8 = 4;
/// Stun (CR 122.1d): a permanent that would become untapped has one removed
/// instead.
pub const STUN: u8 = 5;
/// Page (CR 122.1: a counter with no rules meaning of its own).
pub const PAGE: u8 = 6;
/// Shield (CR 122.1c): removed instead of the damage dealt to or the
/// destruction of the permanent it is on (`gx-view::repl_index` rules
/// entries, `gx-core::replace::counters`).
pub const SHIELD: u8 = 7;
/// Finality (CR 122.1h): a permanent that would be put into a graveyard from
/// the battlefield is exiled instead (`gx-view::repl_index`).
pub const FINALITY: u8 = 8;
/// Hone (CR 122.1j): an Equipment with one attached to a creature gives it
/// +1/+0 (`gx-view::ce::builtin::BUILTIN_HONE_ROUTINE`, layer 7c).
pub const HONE: u8 = 9;
/// Lore (CR 122.1, 715.3): a Saga's progress.
pub const LORE: u8 = 10;
/// Level (CR 122.1, 711.2): a leveler's progress.
pub const LEVEL: u8 = 11;
/// Charge (CR 122.1; a Spacecraft's station counters, 722.2).
pub const CHARGE: u8 = 12;
/// Gold (CR 122.1: a counter with no rules meaning of its own).
pub const GOLD: u8 = 13;
/// Soul (CR 122.1: a counter with no rules meaning of its own).
pub const SOUL: u8 = 14;
/// Incubation (CR 122.1: a counter with no rules meaning of its own).
pub const INCUBATION: u8 = 15;
/// Fellowship (CR 122.1: a counter with no rules meaning of its own).
pub const FELLOWSHIP: u8 = 16;
/// Divinity (CR 122.1: a counter with no rules meaning of its own).
pub const DIVINITY: u8 = 17;
/// Revival (CR 122.1: a counter with no rules meaning of its own).
pub const REVIVAL: u8 = 18;
/// Wish (CR 122.1: a counter with no rules meaning of its own).
pub const WISH: u8 = 19;
/// Bait (CR 122.1: a counter with no rules meaning of its own).
pub const BAIT: u8 = 20;
/// Stash (CR 122.1: a counter with no rules meaning of its own).
pub const STASH: u8 = 21;
/// Time (CR 122.1, 702.62a): suspend counts its card down with them
/// (`gx_core::trigger::suspend`).
pub const TIME: u8 = 22;

/// The count of counter kind `id` on a slot (CR 122): its inline cells,
/// then its spill chain in the store's counter pool (01; F16).
pub fn counters_of(f: &Facts<'_>, s: &Slot, id: u8) -> u32 {
    counters_in(f.counter_spill, s, id)
}

/// [`counters_of`] over the counter pool `pool` itself.
pub fn counters_in(pool: &[CounterCell], s: &Slot, id: u8) -> u32 {
    // CR 122.1: a stack ability has no counters (`counters_1` carries event amount).
    if s.stack_source != 0 {
        return 0;
    }
    let hit = |c: u32| c != 0 && c & 0xff == u32::from(id);
    if let Some(c) = [s.counters_0, s.counters_1, s.counters_2]
        .into_iter()
        .find(|&c| hit(c))
    {
        return c >> 8;
    }
    let mut cell = s.spill;
    // A chain is at most the pool long; a longer walk is a corrupt chain.
    for _ in 0..pool.len() {
        let Some(c) = pool.get(usize::from(cell)) else {
            return 0;
        };
        if hit(c.cell) {
            return c.cell >> 8;
        }
        cell = c.next;
    }
    0
}

/// Every counter on a slot, of any kind (CR 122.1): the sum of its inline
/// cells and its spill chain. Loyalty and defense counters count (CR 306.5b,
/// 310.4b: they are counters on the object).
pub fn counters_total(pool: &[CounterCell], s: &Slot) -> u32 {
    // CR 122.1: a stack ability has no counters (`counters_1` carries event amount).
    if s.stack_source != 0 {
        return 0;
    }
    let mut n: u32 = [s.counters_0, s.counters_1, s.counters_2]
        .into_iter()
        .map(|c| c >> 8)
        .sum();
    let mut cell = s.spill;
    // A chain is at most the pool long; a longer walk is a corrupt chain.
    for _ in 0..pool.len() {
        let Some(c) = pool.get(usize::from(cell)) else {
            break;
        };
        n = n.saturating_add(c.cell >> 8);
        cell = c.next;
    }
    n
}

/// The count a filter's counters atom reads off a slot (`Candidate::counters`,
/// CR 122.1): the count of counter kind `kind`, or every counter for
/// `gx_prog::filter::atom::ANY_COUNTER`, clamped to `i16::MAX`.
pub fn filter_count(pool: &[CounterCell], s: &Slot, kind: u8) -> i16 {
    let any = kind == gx_prog::filter::atom::ANY_COUNTER;
    let n = if any && gx_state::mutant::on("counter-any-reads-plus-one-only") {
        counters_in(pool, s, PLUS_ONE)
    } else if any || gx_state::mutant::on("counter-count-ignores-kind") {
        counters_total(pool, s)
    } else {
        counters_in(pool, s, kind)
    };
    i16::try_from(n).unwrap_or(i16::MAX)
}
