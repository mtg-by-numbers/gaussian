//! The schema hash is the documented byte sequence (22 "Schema and hash"):
//! a test vector computed independently of `Schema::hash`, the reference
//! encoder's pinned digest, and a change to any hashed field changes it.

gx_alloc::install!();

use gx_encode::rows::ROWS_1;
use gx_encode::schema::{Block, Elem, HASH_FORMAT, Rows, Schema};

const TINY_BLOCKS: [Block; 1] = [Block {
    name: "a",
    elem: Elem::Num,
    width: 2,
    rows: Rows::Fixed(1),
}];

const TINY: Schema = Schema {
    name: "t",
    version: 1,
    blocks: &TINY_BLOCKS,
    options: Block {
        name: "o",
        elem: Elem::Id,
        width: 1,
        rows: Rows::Max(4),
    },
    hidden: false,
};

/// The bytes 22 lists for `TINY`, written out by hand.
fn tiny_bytes() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"gxenc/1\0");
    b.extend_from_slice(&[1, 0, 0, 0, b't']); // name
    b.extend_from_slice(&[1, 0, 0, 0]); // version
    b.push(0); // hidden
    b.extend_from_slice(&[1, 0, 0, 0]); // one state block
    b.extend_from_slice(&[1, 0, 0, 0, b'a', 0, 2, 0, 0, 1, 0]); // "a", Num, width 2, fixed 1
    b.extend_from_slice(&[1, 0, 0, 0, b'o', 2, 1, 0, 1, 4, 0]); // "o", Id, width 1, max 4
    b
}

fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[test]
fn the_hash_is_fnv1a_over_the_documented_bytes() {
    assert_eq!(HASH_FORMAT, b"gxenc/1\0");
    assert_eq!(TINY.hash(), fnv1a(&tiny_bytes()));
    assert_eq!(TINY.hash(), 0xca7e_ac48_c371_29d8, "the test vector");
}

/// `rows/1`'s digest: a net header written for it carries this. A change
/// here is a new encoder version, never an edit of this number alone.
#[test]
fn the_reference_encoder_hash_is_pinned() {
    assert_eq!(ROWS_1.hash(), 0x2b32_3bbe_03c3_3cc8);
    assert_eq!(ROWS_1.check(), Ok(()));
}

#[test]
fn every_hashed_field_changes_the_hash() {
    let base = TINY.hash();
    static BLOCKS2: [Block; 1] = [Block {
        width: 3,
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS3: [Block; 1] = [Block {
        rows: Rows::Max(1),
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS4: [Block; 1] = [Block {
        elem: Elem::Bits,
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS5: [Block; 1] = [Block {
        name: "b",
        ..TINY_BLOCKS[0]
    }];
    let variants = [
        Schema { name: "u", ..TINY },
        Schema { version: 2, ..TINY },
        Schema {
            hidden: true,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS2,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS3,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS4,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS5,
            ..TINY
        },
        Schema {
            blocks: &[],
            ..TINY
        },
        Schema {
            options: Block {
                width: 2,
                ..TINY.options
            },
            ..TINY
        },
    ];
    for (i, v) in variants.iter().enumerate() {
        assert_ne!(v.hash(), base, "variant {i}");
    }
}

#[test]
fn sizes_and_offsets_follow_the_blocks() {
    let s = &ROWS_1;
    let total: usize = s
        .blocks
        .iter()
        .map(|b| usize::from(b.width) * b.rows.max())
        .sum();
    assert_eq!(s.cells(), total);
    assert_eq!(s.offset(0), 0);
    assert_eq!(
        s.offset(1),
        usize::from(s.blocks[0].width) * s.blocks[0].rows.max()
    );
    assert_eq!(s.block("objects"), Some(2));
    assert_eq!(s.option_cells(3), 3 * usize::from(s.options.width));
}

#[test]
fn a_malformed_schema_is_refused() {
    static DUP: [Block; 2] = [TINY_BLOCKS[0], TINY_BLOCKS[0]];
    static ZERO_W: [Block; 1] = [Block {
        width: 0,
        ..TINY_BLOCKS[0]
    }];
    static ZERO_ROWS: [Block; 1] = [Block {
        rows: Rows::Fixed(0),
        ..TINY_BLOCKS[0]
    }];
    assert!(Schema { name: "", ..TINY }.check().is_err());
    assert!(
        Schema {
            blocks: &DUP,
            ..TINY
        }
        .check()
        .is_err()
    );
    assert!(
        Schema {
            blocks: &ZERO_W,
            ..TINY
        }
        .check()
        .is_err()
    );
    assert!(
        Schema {
            blocks: &ZERO_ROWS,
            ..TINY
        }
        .check()
        .is_err()
    );
    assert!(
        Schema {
            options: Block {
                name: "a",
                ..TINY.options
            },
            ..TINY
        }
        .check()
        .is_err(),
        "the option block shares a state block's name"
    );
}
