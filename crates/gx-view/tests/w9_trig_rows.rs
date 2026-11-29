//! `trig_index`'s E-bit set rows read a word at a time (audit row C8):
//! the word decoder gives the same set as the byte-at-a-time reference it
//! replaced, over random rows of every length up to past the set's size,
//! and allocates nothing (08 "Data"; D24).

gx_alloc::install!();

use gx_state::rng::Xoshiro256;
use gx_view::trig_index::rows::set_from_bytes;
use gx_view::trig_index::{Bits, EMPTY, MAX_E};

/// The byte-at-a-time decoder `set_from_bytes` replaced, kept as the
/// reference.
fn reference(src: &[u8]) -> Bits {
    let mut b = EMPTY;
    for (i, x) in src.iter().enumerate() {
        if let Some(w) = b.get_mut(i / 8) {
            *w |= u64::from(*x) << (8 * (i % 8));
        }
    }
    b
}

#[test]
fn word_decoder_matches_the_byte_reference() {
    let mut rng = Xoshiro256::from_seed(0x0c8);
    let mut buf = [0u8; MAX_E / 8 + 24];
    let armed = gx_alloc::check::arm();
    for round in 0..4000u32 {
        for x in buf.iter_mut() {
            // Sparse rows as well as dense ones.
            *x = match round % 3 {
                0 => rng.below(256) as u8,
                1 => u8::from(rng.below(16) == 0) << rng.below(8),
                _ => 0xFF,
            };
        }
        let len = rng.below(buf.len() as u32 + 1) as usize;
        let src = buf.get(..len).unwrap_or(&[]);
        assert_eq!(
            set_from_bytes(src),
            reference(src),
            "round {round} len {len}"
        );
    }
    for len in 0..=buf.len() {
        let src = buf.get(..len).unwrap_or(&[]);
        assert_eq!(set_from_bytes(src), reference(src), "len {len}");
    }
    assert_eq!(armed.disarm(), 0);
}
