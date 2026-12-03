//! The blob hash skips runs of zero bytes a word at a time (`codec::hash`): the
//! result is the byte-at-a-time FNV-1a fold's, over every length and every
//! placement of a zero run.
//!
//! Design: docs/hld/12-state-blob.md, "Hash".

gx_alloc::install!();

use gx_blob::codec::hash;

/// The reference: 128-bit FNV-1a, one byte at a time.
fn naive(bytes: &[u8]) -> u128 {
    const BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    bytes
        .iter()
        .fold(BASIS, |h, b| (h ^ u128::from(*b)).wrapping_mul(PRIME))
}

#[test]
fn the_zero_word_skip_equals_the_byte_fold() {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for len in 0..70usize {
        for zero_from in 0..=len {
            for zero_to in zero_from..=len {
                let mut b: Vec<u8> = (0..len).map(|_| next() as u8 | 1).collect();
                b[zero_from..zero_to].fill(0);
                assert_eq!(
                    hash(&b),
                    naive(&b),
                    "len {len}, zeros {zero_from}..{zero_to}"
                );
            }
        }
    }
    assert_eq!(hash(&[0; 4096]), naive(&[0; 4096]));
    assert_eq!(hash(&[]), naive(&[]));
}
