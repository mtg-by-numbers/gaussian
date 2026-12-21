//! Oracle tests for `gx_state::free_scan::first_set_from` (issue #475):
//! word-at-a-time free-bitmap scan vs bit-by-bit `zone::bit` oracle across
//! word boundaries and 2,000 seeded random cases, plus `Store::alloc_slot`.

gx_alloc::install!();

use gx_state::free_scan::first_set_from;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4::Store;
use gx_state::zone::{self, Pos};

const WORDS: usize = 20;
const BITS: usize = WORDS * 32;
const EDGES: [usize; 11] = [0, 1, 31, 32, 33, 63, 64, 65, 638, 639, 640];
const SPEC_EDGES: [usize; 6] = [0, 31, 32, 33, 639, 640];

/// Bit-by-bit oracle matching the old `(from..end).find(|&i| zone::bit(words, i))`.
fn oracle(words: &[u32], from: usize, end: usize) -> Option<usize> {
    let limit = end.min(words.len() * 32);
    (from..limit).find(|&i| zone::bit(words, i))
}

#[test]
fn edges_and_word_boundaries() {
    let armed = gx_alloc::check::arm();

    // Empty slice never panics and returns None.
    assert_eq!(first_set_from(&[], 0, 0), None);
    assert_eq!(first_set_from(&[], 0, 32), None);
    assert_eq!(first_set_from(&[], 5, 64), None);

    // All-zero bitmap across all edge pairs.
    let zeros = [0u32; WORDS];
    for &from in &EDGES {
        for &end in &EDGES {
            assert_eq!(
                first_set_from(&zeros, from, end),
                oracle(&zeros, from, end),
                "zeros from={from} end={end}"
            );
        }
    }

    // All-ones bitmap across all edge pairs, including end > slice bit length.
    let ones = [u32::MAX; WORDS];
    for &from in &EDGES {
        for &end in &EDGES {
            assert_eq!(
                first_set_from(&ones, from, end),
                oracle(&ones, from, end),
                "ones from={from} end={end}"
            );
        }
        assert_eq!(
            first_set_from(&ones, from, BITS + 17),
            oracle(&ones, from, BITS + 17),
            "ones clamp from={from}"
        );
    }

    // Single set bit at every critical boundary tested against every (from, end) edge pair.
    for &bit in &[0usize, 1, 30, 31, 32, 33, 63, 64, 65, 399, 400, 638, 639] {
        let mut words = [0u32; WORDS];
        zone::set_bit(&mut words, bit, true);
        for &from in &SPEC_EDGES {
            for &end in &SPEC_EDGES {
                assert_eq!(
                    first_set_from(&words, from, end),
                    oracle(&words, from, end),
                    "single bit={bit} from={from} end={end}"
                );
            }
        }
    }

    assert_eq!(armed.disarm(), 0);
}

#[test]
fn matches_bit_oracle_on_2000_seeded_cases() {
    let armed = gx_alloc::check::arm();
    let mut rng = Xoshiro256::from_seed(0x4750_0475);

    for case in 0..2_000usize {
        let mut words = [0u32; WORDS];
        match case % 4 {
            // Dense random words.
            0 => {
                for w in &mut words {
                    *w = rng.next_u64() as u32;
                }
            }
            // Sparse: 1 to 6 random set bits across the 640-bit map.
            1 => {
                let count = 1 + (rng.next_u64() as usize % 6);
                for _ in 0..count {
                    let b = rng.next_u64() as usize % BITS;
                    zone::set_bit(&mut words, b, true);
                }
            }
            // Four-seat Commander profile: slots 0..400 occupied (0 bits), tail random.
            2 => {
                for w in words.iter_mut().skip(12) {
                    *w = rng.next_u64() as u32;
                }
                // Clear bits 384..400 in word 12 so 0..400 are all occupied.
                words[12] &= !((1u32 << 16) - 1);
            }
            // Random word-level zeroing with sparse words.
            _ => {
                for w in &mut words {
                    let r = rng.next_u64();
                    *w = if r & 3 == 0 { (r >> 32) as u32 } else { 0 };
                }
            }
        }

        let (from, end) = match case % 5 {
            0 => {
                let f = SPEC_EDGES[rng.next_u64() as usize % SPEC_EDGES.len()];
                let e = SPEC_EDGES[rng.next_u64() as usize % SPEC_EDGES.len()];
                (f, e)
            }
            1 => {
                let f = SPEC_EDGES[rng.next_u64() as usize % SPEC_EDGES.len()];
                let e = rng.next_u64() as usize % (BITS + 1);
                (f, e)
            }
            2 => {
                let f = rng.next_u64() as usize % (BITS + 1);
                let e = SPEC_EDGES[rng.next_u64() as usize % SPEC_EDGES.len()];
                (f, e)
            }
            _ => {
                let f = rng.next_u64() as usize % (BITS + 1);
                let e = rng.next_u64() as usize % (BITS + 1);
                (f, e)
            }
        };

        assert_eq!(
            first_set_from(&words, from, end),
            oracle(&words, from, end),
            "case={case} from={from} end={end}"
        );
    }

    assert_eq!(armed.disarm(), 0);
}

#[test]
fn store_alloc_slot_matches_oracle() {
    let mut st = Box::new(Store::EMPTY);
    let armed = gx_alloc::check::arm();

    assert_eq!(st.alloc_slot(), Some(0));

    // Occupy slots 0..400 (simulating four 100-card decks).
    for i in 0..400u16 {
        let seat = (i / 100) as u8;
        st.create(i, 1, 0, seat, zone::library(usize::from(seat)), Pos::Bottom)
            .unwrap();
    }
    assert_eq!(st.alloc_slot(), Some(400));

    // Create a hole at word boundary 32 and verify alloc_slot finds it.
    st.zone_move(
        32,
        zone::library(0),
        zone::NONE,
        Pos::Top,
        zone::Cause::Cease,
    )
    .unwrap();
    assert_eq!(st.alloc_slot(), Some(32));

    // Create an earlier hole at bit 31 and verify alloc_slot finds 31.
    st.zone_move(
        31,
        zone::library(0),
        zone::NONE,
        Pos::Top,
        zone::Cause::Cease,
    )
    .unwrap();
    assert_eq!(st.alloc_slot(), Some(31));

    // Refill both holes and fill all remaining slots up to 640.
    st.create(31, 1, 0, 0, zone::library(0), Pos::Bottom)
        .unwrap();
    st.create(32, 1, 0, 0, zone::library(0), Pos::Bottom)
        .unwrap();
    for i in 400..640u16 {
        st.create(i, 1, 0, 0, zone::battlefield(4), Pos::Bottom)
            .unwrap();
    }
    assert_eq!(st.alloc_slot(), None);

    assert_eq!(armed.disarm(), 0);
}

#[test]
fn patch_pool_free_mask_scans_1_based_ids() {
    let mut st = Box::new(Store::EMPTY);
    let armed = gx_alloc::check::arm();
    let len = st.patches.len();
    assert_eq!(
        gx_state::event::emit::alloc_patch(&st.patches_free, len),
        Some(1)
    );
    // Fill every patch up to word boundary 32 and past it to `len`.
    for i in 0..len {
        zone::set_bit(&mut st.patches_free, i, false);
    }
    assert_eq!(
        gx_state::event::emit::alloc_patch(&st.patches_free, len),
        None
    );
    // Open a hole at bit 32 (id 33), then an earlier hole at bit 31 (id 32).
    zone::set_bit(&mut st.patches_free, 32, true);
    assert_eq!(
        gx_state::event::emit::alloc_patch(&st.patches_free, len),
        Some(33)
    );
    zone::set_bit(&mut st.patches_free, 31, true);
    assert_eq!(
        gx_state::event::emit::alloc_patch(&st.patches_free, len),
        Some(32)
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn store_alloc_slot_all_layouts_match_oracle() {
    // n2 (S = 320), n4 (S = 640), n8 (S = 1280) with holes at word boundaries.
    macro_rules! check_layout {
        ($m:ident) => {{
            let mut st = Box::new(gx_state::store::$m::Store::EMPTY);
            let armed = gx_alloc::check::arm();
            let s = gx_state::store::$m::S;
            let mut rng = Xoshiro256::from_seed(0xA110_C000 + s as u64);
            for step in 0..300usize {
                let hi = usize::from(st.header.slot_high);
                let expected = (0..s.min(hi + 1))
                    .find(|&i| zone::bit(&st.free, i))
                    .map(|i| i as u16);
                assert_eq!(
                    st.alloc_slot(),
                    expected,
                    "layout={} step={step}",
                    stringify!($m)
                );
                if step % 3 == 0 && hi > 0 {
                    // Cease a random live slot to open a hole below slot_high.
                    let pick = (rng.next_u64() as usize) % hi;
                    let z = st.slots[pick].zone;
                    if z != zone::NONE {
                        st.zone_move(pick as u16, z, zone::NONE, Pos::Top, zone::Cause::Cease)
                            .unwrap();
                    }
                } else if let Some(slot) = expected {
                    st.create(slot, 1, 0, 0, zone::library(0), Pos::Bottom)
                        .unwrap();
                }
            }
            assert_eq!(armed.disarm(), 0);
        }};
    }

    check_layout!(n2);
    check_layout!(n4);
    check_layout!(n8);
}
