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

/// Non-±1/±1 power/toughness counters (CR 122.1a, 613.4c): `(name, id, dp, dt)`
/// using ids `0x70..=0x7E`, below `KEYWORD_FROM` (`0x80`) and clear of
/// `PLAIN_COUNTERS` (`0x20..`) and the `keyword-counters-plain` mutant (`0x7F`).
pub const PT_COUNTERS: &[(&str, u8, i8, i8)] = &[
    ("+0/+1", 0x70, 0, 1),
    ("+0/+2", 0x71, 0, 2),
    ("+1/+0", 0x72, 1, 0),
    ("+1/+2", 0x73, 1, 2),
    ("+2/+0", 0x74, 2, 0),
    ("+2/+2", 0x75, 2, 2),
    ("-0/-1", 0x76, 0, -1),
    ("-0/-2", 0x77, 0, -2),
    ("-1/-0", 0x78, -1, 0),
    ("-2/-1", 0x79, -2, -1),
    ("-2/-2", 0x7A, -2, -2),
    ("+2/+1", 0x7B, 2, 1),
    ("-2/-0", 0x7C, -2, 0),
    ("+1/-1", 0x7D, 1, -1),
    ("-1/+1", 0x7E, -1, 1),
];

/// Power and toughness adjustment of one counter of kind `id` (CR 122.1a, 613.4c).
#[inline]
pub const fn pt_delta(id: u8) -> Option<(i8, i8)> {
    match id {
        PLUS_ONE => Some((1, 1)),
        MINUS_ONE => Some((-1, -1)),
        0x70 => Some((0, 1)),
        0x71 => Some((0, 2)),
        0x72 => Some((1, 0)),
        0x73 => Some((1, 2)),
        0x74 => Some((2, 0)),
        0x75 => Some((2, 2)),
        0x76 => Some((0, -1)),
        0x77 => Some((0, -2)),
        0x78 => Some((-1, 0)),
        0x79 => Some((-2, -1)),
        0x7A => Some((-2, -2)),
        0x7B => Some((2, 1)),
        0x7C => Some((-2, 0)),
        0x7D => Some((1, -1)),
        0x7E => Some((-1, 1)),
        _ => None,
    }
}

/// The count of counter kind `id` on a slot (CR 122): its inline cells,
/// then its spill chain in the store's counter pool (01; F16).
#[inline]
pub fn counters_of(f: &Facts<'_>, s: &Slot, id: u8) -> u32 {
    counters_in(f.counter_spill, s, id)
}

/// [`counters_of`] over the counter pool `pool` itself.
#[inline]
pub fn counters_in(pool: &[CounterCell], s: &Slot, id: u8) -> u32 {
    // CR 122.1: a stack ability has no counters (`counters_1` carries event amount).
    if s.stack_source != 0 {
        return 0;
    }
    if (s.counters_0 | s.counters_1 | s.counters_2) == 0 && usize::from(s.spill) >= pool.len() {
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
    let mut n = 0u32;
    each_kind(pool, s, |_, held| n = n.saturating_add(held));
    n
}

/// Each kind of counter on a slot and how many of it (CR 122.1): its inline cells, then its spill
/// chain; each kind sits in one cell.
#[inline]
pub fn each_kind(pool: &[CounterCell], s: &Slot, mut f: impl FnMut(u8, u32)) {
    // CR 122.1: a stack ability has no counters (`counters_1` carries event amount).
    if s.stack_source != 0 {
        return;
    }
    let mut held = |c: u32| {
        if c >> 8 != 0 {
            f(c as u8, c >> 8);
        }
    };
    [s.counters_0, s.counters_1, s.counters_2]
        .into_iter()
        .for_each(&mut held);
    let mut cell = s.spill;
    // A chain is at most the pool long; a longer walk is a corrupt chain.
    for _ in 0..pool.len() {
        let Some(c) = pool.get(usize::from(cell)) else {
            break;
        };
        held(c.cell);
        cell = c.next;
    }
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
    // Leveler wrong engines (CR 711.2a, 711.2b, 711.5), each one misreads the
    // level count: one high (the first band starts early), never past three
    // (a band's upper end is never passed), back to zero past five (an open
    // band stops).
    let n = if kind != LEVEL {
        n
    } else if gx_state::mutant::on("level-counters-read-one-high") {
        n.saturating_add(1)
    } else if gx_state::mutant::on("level-counters-stop-at-three") {
        n.min(3)
    } else if gx_state::mutant::on("level-counters-wrap-past-five") && n > 5 {
        0
    } else {
        n
    };
    i16::try_from(n).unwrap_or(i16::MAX)
}

/// CR 704.5r: the counter kind of the permanent in slot `si` that is over the
/// limit its card states on itself, and by how many. `held` reads how many of a
/// kind the caller counts. Nothing when it has lost its abilities (CR 613.1f).
/// A copy states the copied face's limit (CR 707.2), a merged permanent every component's (CR 702.140e).
#[cold]
#[inline(never)]
pub fn over_limit(
    prog: &dyn crate::derive::Program,
    (v, patches): (
        &crate::derive::View<'_>,
        &[gx_state::store::d11_copy_faces::Patch],
    ),
    (s, si): (&Slot, usize),
    e: &gx_state::store::d06_layers::ChEntry,
    held: impl Fn(u8) -> u32,
) -> Option<(u8, u32)> {
    if e.flags & crate::chars::ch_flag::LOST_ALL != 0 {
        return None;
    }
    let copies = crate::chars::copies(v.ce_orders);
    let mut faces = crate::chars::ability_faces(prog, (copies, patches), s, v.chars, si);
    let (kind, held, over) = faces.find_map(|(card, face)| {
        let (kind, max) = prog.counter_limit(card, face)?;
        let held = held(kind);
        let over = held.checked_sub(u32::from(max)).filter(|&n| n > 0)?;
        Some((kind, held, over))
    })?;
    // Engine point (CR 704.5r): only the excess goes, not every counter of the kind.
    let over = if gx_state::mutant::on("counter-limit-removes-all") {
        held
    } else {
        over
    };
    Some((kind, over))
}
