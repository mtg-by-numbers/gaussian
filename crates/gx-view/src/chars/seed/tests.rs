use super::*;
use crate::ce::part::NoProgram;
use crate::derive::{Buffer, Source, Work};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived, Store};

/// Seeds a fresh n4 world with slot high-water mark `hi` after `setup`
/// poked its `ce_orders` and `ce_entries`; returns what [`seed`] found and
/// whether `slot` is in R.
fn seeded_hi(
    full: bool,
    hi: usize,
    setup: impl FnOnce(&mut [u8], &mut [u8]),
    slot: usize,
) -> (Seeded, bool) {
    let g = Store::EMPTY;
    let mut d = Derived::ZERO;
    let mut x = Scratch::ZERO;
    let facts = g.facts();
    let mut parts = d.parts();
    parts.dr.raise_high(hi);
    let mut work = x.walk_parts();
    setup(&mut *parts.ce_orders, &mut *parts.ce_entries);
    let mut r = Refresh {
        facts: &facts,
        parts: &mut parts,
        prog: &NoProgram,
        work: &mut work,
        full,
        take_seat: 0,
        take_slot: 0,
    };
    let out = seed(&mut r, full.then_some(Reach::All));
    let in_r = derive::has(r.work.sets, slot);
    (out, in_r)
}

/// An empty store (high-water mark 0) has no slot to walk: a full seed
/// leaves R empty (#357).
#[test]
fn full_seed_of_an_empty_store_is_empty() {
    let (out, _) = seeded_hi(true, 0, |_, _| {}, 0);
    assert!(out.all);
    assert!(!out.nonempty);
}

/// Five static layer-2 entries sourced by slots 5 to 9 (so R would be
/// listed), all added since the last walk, with one delta slot, 3, and a
/// control entry another can reach.
fn added_layer2(orders: &mut [u8], ents: &mut [u8]) {
    let n = 5usize;
    orders[ce::head::COUNT..ce::head::COUNT + 2].copy_from_slice(&(n as u16).to_le_bytes());
    orders[ce::head::FLAGS..ce::head::FLAGS + 2].copy_from_slice(&ce::head::CHANGED.to_le_bytes());
    orders[ce::head::SPECIAL..ce::head::SPECIAL + 4]
        .copy_from_slice(&ce::head::special::CONTROL_REACHED.to_le_bytes());
    orders[ce::head::DELTA] = 1 << 3;
    for i in 0..n {
        let at = CeEntry::SIZE * i;
        ents[at..at + 4].copy_from_slice(&(5 + i as u32).to_le_bytes());
        ents[at + 15] = layer::L2;
        ents[at + 16..at + 18].copy_from_slice(&ce::NO_RECORD.to_le_bytes());
    }
}

/// R seeded only by an added entry's delta slot still walks static layer
/// 2's sources below `hi` (CR 613.1b), and an added seed lists nothing (#357).
#[test]
fn delta_only_seed_walks_layer2_sources_and_lists_nothing() {
    let (out, in_r) = seeded_hi(false, 16, added_layer2, 3);
    assert!(in_r && out.nonempty, "the delta slot");
    assert_eq!(out.listed, 0, "an added seed lists nothing");
    let (_, src) = seeded_hi(false, 16, added_layer2, 7);
    assert!(src, "a static layer-2 source joins R with the delta slot");
    // Sources at or past `hi` (slot 8 when hi == 8) are skipped (#356).
    let (_, past) = seeded_hi(false, 8, added_layer2, 8);
    assert!(!past, "a source at or past high() is not added to R");
    // CeRecord layer-2 entries (record != NO_RECORD) read their controller
    // from the store record, never `walk[src]`, so their source is skipped (#356).
    let (_, rec_src) = seeded_hi(
        false,
        16,
        |orders, ents| {
            added_layer2(orders, ents);
            // Turn entry 2 (src 7) into a CeRecord entry (record = 0).
            let at = CeEntry::SIZE * 2;
            ents[at + 16..at + 18].copy_from_slice(&0u16.to_le_bytes());
        },
        7,
    );
    assert!(!rec_src, "a CeRecord layer-2 source is not added to R");
}
