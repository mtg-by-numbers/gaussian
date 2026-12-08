//! `repl_index::unearth::live_links` against a row-by-row scan of the links
//! pool's free mask: the same indices, in the same order, for empty, full,
//! sparse and partial-tail masks (the linked-ability pool, docs/hld/05).

gx_alloc::install!();

use gx_view::repl_index::unearth::{has_live_links, live_links};

/// The reference: every row below `len` whose free bit is clear.
fn naive(free: &[u32], len: usize) -> Vec<usize> {
    (0..len)
        .filter(|&i| free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0))
        .collect()
}

fn check(free: &[u32], len: usize) {
    let got: Vec<usize> = live_links(free, len).collect();
    assert_eq!(got, naive(free, len), "free {free:08x?} len {len}");
    assert_eq!(
        has_live_links(free, len),
        !got.is_empty(),
        "free {free:08x?} len {len}"
    );
}

#[test]
fn an_all_free_pool_has_no_live_row() {
    for len in [0, 1, 31, 32, 33, 64, 96] {
        check(&[u32::MAX; 3], len);
    }
}

#[test]
fn a_full_pool_yields_every_row_in_order() {
    for len in [0, 1, 31, 32, 33, 64, 96] {
        check(&[0; 3], len);
    }
}

#[test]
fn rows_at_or_past_len_are_never_yielded() {
    // Padding bits past `len` clear (in use) in the tail word must not leak.
    check(&[u32::MAX, 0], 40);
    check(&[u32::MAX, !(1 << 7)], 40);
    check(&[u32::MAX, !(1 << 8)], 40);
}

#[test]
fn a_mask_shorter_than_len_yields_only_its_words() {
    check(&[!0b1010], 100);
}

#[test]
fn sparse_masks_match_the_row_scan() {
    let mut x = 0x9E37_79B9u32;
    for _ in 0..500 {
        let mut free = [0u32; 3];
        for w in &mut free {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            // Mostly free, as in play: a few live rows per word.
            *w = x | x.rotate_left(11) | x.rotate_left(23);
        }
        check(&free, (x % 97) as usize);
    }
}
