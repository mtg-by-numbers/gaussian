//! The chain hash, `gxchain64` v1: golden vectors every exporter must match
//! (docs/hld/03-events-journal.md, open question 2; the definition is in
//! gx-log's crate doc). A change to any vector is a change to the log format.

gx_alloc::install!();

use gx_log::log::{FullRing, Row, SEED, chain, step};
use gx_state::event::Event;

const ZERO: Row = [0; 16];
const ASC: Row = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
const FF: Row = [0xff; 16];

fn thousand() -> Vec<Row> {
    (0..1000usize)
        .map(|i| core::array::from_fn(|j| (((16 * i + j) * 37 + 11) % 256) as u8))
        .collect()
}

#[test]
fn golden_vectors() {
    assert_eq!(SEED, 0x6a09_e667_f3bc_c908);
    assert_eq!(chain(&[] as &[Row]), 0x6a09_e667_f3bc_c908);
    assert_eq!(chain(&[ZERO]), 0xe385_5d03_1983_5b6a);
    assert_eq!(chain(&[ASC]), 0x2f5b_2cee_248e_9380);
    assert_eq!(chain(&[FF]), 0xc9b4_8c73_9f84_2fbd);
    assert_eq!(chain(&[ZERO, ASC, FF]), 0xf7eb_eee1_2323_3546);
    assert_eq!(chain(&thousand()), 0x1bea_16c7_e22e_ec17);
    assert_eq!(step(0, &ASC), 0x1bd5_1036_c3bb_02d3);
}

/// The ring folds exactly `chain` over the rows it holds.
#[test]
fn ring_hash_is_the_chain_of_its_rows() {
    let rows = thousand();
    let mut ring = FullRing::new();
    for r in &rows {
        ring.append(&Event::from_bytes(r));
    }
    assert_eq!(ring.hash(), 0x1bea_16c7_e22e_ec17);
    assert_eq!(ring.hash(), chain(ring.rows()));
    assert!(ring.rows().eq(rows.iter()));
}

/// Any one changed byte in any one row changes the hash (each step is a
/// bijection of the running hash and of each row word).
#[test]
fn one_changed_byte_always_changes_the_hash() {
    let rows = thousand();
    let base = chain(&rows);
    for i in [0usize, 1, 499, 999] {
        for j in 0..16 {
            for bit in [0u8, 7] {
                let mut r = rows.clone();
                r[i][j] ^= 1 << bit;
                assert_ne!(chain(&r), base, "row {i} byte {j} bit {bit}");
            }
        }
    }
    // Order matters too.
    assert_ne!(chain(&[ZERO, ASC]), chain(&[ASC, ZERO]));
}
