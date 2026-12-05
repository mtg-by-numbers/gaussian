//! Byte-ledger pins: every store, `derived` and `Scratch` row of 01's ledger,
//! and their totals, at four seats (N=4, S=640) and eight (N=8, S=1,280).
//!
//! Design: docs/hld/01-store-identity-zones.md, "Byte ledger" (D8, D17);
//! docs/hld/14-speed-alloc.md, "Scratch" (D2).

gx_alloc::install!();

use core::mem::{align_of, offset_of, size_of};
use gx_state::scratch::Scratch;
use gx_state::store::{Derived, Store, n4, n8};

/// Bytes from field `a` up to field `b` (or the end) of a struct: one ledger row.
macro_rules! rows {
    ($t:ty, $total:expr; $($a:ident),+ $(,)?) => {{
        let offs = [$(offset_of!($t, $a)),+];
        let names = [$(stringify!($a)),+];
        let mut out = Vec::new();
        for i in 0..offs.len() {
            let end = if i + 1 < offs.len() { offs[i + 1] } else { $total };
            out.push((names[i], end - offs[i]));
        }
        out
    }};
}

/// Ledger rows of the store, in ledger order: (first region of the row, bytes at 4 seats, at 8).
/// A pool row's bytes include its free mask. `pad_*` rows are the ledger's padding rows.
const STORE_ROWS: &[(&str, usize, usize)] = &[
    ("header", 64, 64),
    ("seats", 384, 768),
    // D-ARCH1: 16 B per seat.
    ("seat_facts", 64, 128),
    ("cmd_damage", 32, 128),
    ("pad_slots", 32, 0),
    ("slots", 40_960, 81_920),
    // D-ARCH1: the facts word, 8 B per slot.
    ("facts", 5_120, 10_240),
    ("free", 80, 160),
    ("pad_order", 48, 32),
    ("order", 1_280, 2_560),
    ("zones", 180, 324),
    // #1994: 72-byte LKI rows (eight subtype cells in the chars copy).
    ("lki", 6_928, 13_848),
    ("lki_spill_pool", 1_288, 2_568),
    ("pad_control", 52, 28),
    // 16 B over ledger v2 at both seat counts: the 56-byte turn plan (#225, #870).
    ("control", 3_912, 7_752),
    ("mark_buffer", 45_600, 90_720),
    ("pending", 3_864, 7_720),
    ("delayed", 968, 1_936),
    ("trig_records", 656, 1_304),
    ("shields", 648, 1_296),
    ("ce", 4_504, 9_000),
    ("locked", 1_288, 2_568),
    ("combat", 20, 24),
    ("combatants", 2_560, 5_120),
    ("block_pairs", 640, 1_280),
    ("targets", 1_320, 2_640),
    ("counter_spill", 976, 1_944),
    ("choices", 664, 1_320),
    ("links", 2_600, 5_200),
    ("patches", 968, 1_936),
    ("piles", 968, 1_928),
    ("stickers", 516, 1_032),
    ("history", 512, 1_024),
    // Re-measured after the links pool doubled to S/2 (D-ARCH1): the end pad
    // absorbs 16 B of it at four seats and 24 B of it at eight.
    ("pad_end", 32, 48),
];

fn store_rows4() -> Vec<(&'static str, usize)> {
    rows!(n4::Store, size_of::<n4::Store>();
        header, seats, seat_facts, cmd_damage, pad_slots, slots, facts, free, pad_order, order, zones, lki, lki_spill_pool,
        pad_control, control, mark_buffer, pending, delayed, trig_records, shields, ce, locked,
        combat, combatants, block_pairs, targets, counter_spill, choices, links, patches, piles,
        stickers, history, pad_end)
}

fn store_rows8() -> Vec<(&'static str, usize)> {
    rows!(n8::Store, size_of::<n8::Store>();
        header, seats, seat_facts, cmd_damage, pad_slots, slots, facts, free, pad_order, order, zones, lki, lki_spill_pool,
        pad_control, control, mark_buffer, pending, delayed, trig_records, shields, ce, locked,
        combat, combatants, block_pairs, targets, counter_spill, choices, links, patches, piles,
        stickers, history, pad_end)
}

/// Store total: 129,728 B at four seats (1,344 B under the 128 KB ceiling,
/// D17), 258,560 B at eight (measured, D17). Four seats is 768 B over the
/// 128,960 B before #1994 widened the LKI rows from 64 to 72 bytes (96 x 8 B;
/// D-CAP-1994b).
#[test]
fn store_totals_match_the_ledger() {
    assert_eq!(size_of::<Store<4, 640>>(), 129_728);
    assert_eq!(size_of::<Store<8, 1280>>(), 258_560);
    assert_eq!(131_072 - size_of::<Store<4, 640>>(), 1_344);
    const { assert!(size_of::<Store<4, 640>>() <= 131_072) };
}

/// Each store region is one ledger row, in ledger order, at its ledger size (D8).
#[test]
fn store_rows_match_the_ledger_in_order() {
    let (r4, r8) = (store_rows4(), store_rows8());
    assert_eq!(r4.len(), STORE_ROWS.len());
    for (i, &(name, b4, b8)) in STORE_ROWS.iter().enumerate() {
        assert_eq!(r4[i], (name, b4), "row {name} at four seats");
        assert_eq!(r8[i], (name, b8), "row {name} at eight seats");
    }
    assert_eq!(STORE_ROWS.iter().map(|r| r.1).sum::<usize>(), 129_728);
    assert_eq!(STORE_ROWS.iter().map(|r| r.2).sum::<usize>(), 258_560);
    // Padding rows: 164 B at four seats, 108 B at eight (re-measured with the
    // S/2 links pool, D-ARCH1).
    let pad = |r: &&(&str, usize, usize)| r.0.starts_with("pad_");
    assert_eq!(
        STORE_ROWS.iter().filter(pad).map(|r| r.1).sum::<usize>(),
        164
    );
    assert_eq!(
        STORE_ROWS.iter().filter(pad).map(|r| r.2).sum::<usize>(),
        108
    );
}

/// `derived`: 105,016 B at four seats, 209,656 B at eight, row by row (D1, D8;
/// #1994: 56-byte `chars` entries).
#[test]
fn derived_rows_match_the_ledger() {
    const ROWS: &[(&str, usize, usize)] = &[
        ("dirty", 5_152, 10_304),
        ("generations", 320, 320),
        ("slot_marks", 480, 960),
        ("chars", 35_840, 71_680),
        ("chars_spill", 5_120, 10_240),
        ("ce_entries", 10_240, 20_480),
        ("ce_members", 2_560, 5_120),
        ("ce_orders", 4_480, 8_960),
        ("repl_index", 6_759, 13_499),
        ("pad_repl", 1, 5),
        ("trig_index", 12_224, 24_424),
        ("pad_trig", 0, 0),
        ("sba_cand", 2_254, 4_494),
        ("pad_sba", 2, 2),
        ("mana_potential", 8_832, 17_664),
        ("cast_cand", 10_240, 20_480),
        ("seat_view", 512, 1_024),
    ];
    let r4 = rows!(n4::Derived, size_of::<n4::Derived>();
        dirty, generations, slot_marks, chars, chars_spill, ce_entries, ce_members, ce_orders, repl_index,
        pad_repl, trig_index, pad_trig, sba_cand, pad_sba, mana_potential, cast_cand, seat_view);
    let r8 = rows!(n8::Derived, size_of::<n8::Derived>();
        dirty, generations, slot_marks, chars, chars_spill, ce_entries, ce_members, ce_orders, repl_index,
        pad_repl, trig_index, pad_trig, sba_cand, pad_sba, mana_potential, cast_cand, seat_view);
    assert_eq!(r4.len(), ROWS.len());
    for (i, &(name, b4, b8)) in ROWS.iter().enumerate() {
        assert_eq!(r4[i], (name, b4), "row {name} at four seats");
        assert_eq!(r8[i], (name, b8), "row {name} at eight seats");
    }
    assert_eq!(size_of::<Derived<4, 640>>(), 105_016);
    assert_eq!(size_of::<Derived<8, 1280>>(), 209_656);
}

/// A fork copies the store and `derived`: 234,744 B at four seats, 468,216 B at eight
/// (D-ARCH1: the facts word, the seat facts and the S/2 links pool; #1994).
#[test]
fn fork_bytes_match_the_ledger() {
    assert_eq!(
        size_of::<Store<4, 640>>() + size_of::<Derived<4, 640>>(),
        234_744
    );
    assert_eq!(
        size_of::<Store<8, 1280>>() + size_of::<Derived<8, 1280>>(),
        468_216
    );
}

/// `Scratch`: 155,224 B at four seats, 293,344 B at eight (D2; 14 "Scratch";
/// the layer-6 grant table is the derived pool's builder).
#[test]
fn scratch_rows_match_the_ledger() {
    const ROWS: &[(&str, usize, usize)] = &[
        ("walk", 35_880, 71_760),
        ("walk_made", 2_048, 2_048),
        ("walk_members", 5_120, 10_240),
        ("grants", 1_280, 2_560),
        ("cant_have", 10_240, 20_480),
        ("nodes", 7_680, 15_360),
        ("arcs", 61_440, 122_880),
        ("etb", 1_120, 2_240),
        ("legal", 4_112, 4_112),
        ("ranks", 3_200, 6_400),
        ("staging", 1_280, 2_560),
        ("staged", 5_120, 10_240),
        ("lki_copies", 4_480, 8_960),
        ("matches", 1_280, 2_560),
        ("zeta", 640, 640),
        ("repl_ev", 10_304, 10_304),
    ];
    use gx_state::scratch::{n4 as s4, n8 as s8};
    let r4 = rows!(s4::Scratch, size_of::<s4::Scratch>();
        walk, walk_made, walk_members, grants, cant_have, nodes, arcs, etb, legal,
        ranks, staging, staged, lki_copies, matches, zeta, repl_ev);
    let r8 = rows!(s8::Scratch, size_of::<s8::Scratch>();
        walk, walk_made, walk_members, grants, cant_have, nodes, arcs, etb, legal,
        ranks, staging, staged, lki_copies, matches, zeta, repl_ev);
    for (i, &(name, b4, b8)) in ROWS.iter().enumerate() {
        assert_eq!(r4[i], (name, b4), "row {name} at four seats");
        assert_eq!(r8[i], (name, b8), "row {name} at eight seats");
    }
    assert_eq!(size_of::<Scratch<4, 640>>(), 155_224);
    assert_eq!(size_of::<Scratch<8, 1280>>(), 293_344);
}

/// The store is 64-aligned and a whole number of lines; `derived` is
/// 8-aligned and a multiple of 8. No byte of either is implicit padding.
#[test]
fn buffers_are_aligned_with_explicit_padding() {
    assert_eq!(align_of::<Store<4, 640>>(), 64);
    assert_eq!(align_of::<Store<8, 1280>>(), 64);
    assert_eq!(align_of::<Derived<4, 640>>(), 8);
    assert_eq!(align_of::<Derived<8, 1280>>(), 8);
    assert_eq!(size_of::<Store<4, 640>>() % 64, 0);
    assert_eq!(size_of::<Store<8, 1280>>() % 64, 0);
    assert_eq!(size_of::<Derived<4, 640>>() % 8, 0);
    assert_eq!(size_of::<Derived<8, 1280>>() % 8, 0);
}

/// The hot regions of 14 ("Hot-region layout") start on 64-byte lines, so
/// each slot is one line (D8; 14).
#[test]
fn hot_regions_start_on_lines() {
    macro_rules! on_lines {
        ($t:ty) => {
            for (name, off) in [
                ("header", offset_of!($t, header)),
                ("seats", offset_of!($t, seats)),
                ("slots", offset_of!($t, slots)),
                ("facts", offset_of!($t, facts)),
                ("order", offset_of!($t, order)),
                ("zones", offset_of!($t, zones)),
                ("control", offset_of!($t, control)),
            ] {
                assert_eq!(off % 64, 0, "{name} of {}", stringify!($t));
            }
        };
    }
    on_lines!(n4::Store);
    on_lines!(n8::Store);
    assert_eq!(offset_of!(n4::Store, slots), 576);
    assert_eq!(offset_of!(n8::Store, slots), 1_088);
    assert_eq!(offset_of!(n4::Store, control), 56_512);
    assert_eq!(offset_of!(n8::Store, control), 112_768);
}
