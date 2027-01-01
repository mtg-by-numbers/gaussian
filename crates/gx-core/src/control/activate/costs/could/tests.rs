//! What an answer that is kept stands on (`facets`; CR 106.7).

use super::*;

/// The words of `derived.generations`, with `v` in word `at`.
fn with(mut words: [u8; 4 * 80], at: usize, v: u32) -> [u8; 4 * 80] {
    words.as_chunks_mut::<4>().0[at] = v.to_le_bytes();
    words
}

/// Every facet's write moves the sum. A word that is no facet's does not: the stamp of the check for
/// ended links may go down by just what a write adds.
#[test]
fn only_the_facets_words_move_the_sum() {
    let was = with([0; 4 * 80], gx_view::derive::links_seen::WORD, 9);
    for bit in 0..64 {
        let moved = sum(&with(was, bit, 5)) != sum(&was);
        assert_eq!(moved, bit < facet::COUNT, "word {bit}");
    }
    let hidden = with(with(was, 0, 1), gx_view::derive::links_seen::WORD, 8);
    assert_ne!(sum(&hidden), sum(&was));
}
