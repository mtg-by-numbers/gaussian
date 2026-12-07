//! The schema hash is the documented byte sequence (22 "Schema and hash"):
//! a test vector computed independently of `Schema::hash`, the reference
//! encoder's pinned digest, and a change to any hashed field (including column
//! name, kind or order) changes it.

gx_alloc::install!();

use gx_encode::rows::ROWS_1;
use gx_encode::schema::{Block, Col, Elem, HASH_FORMAT, Rows, Schema};

const TINY_A_COLS: [Col; 2] = [Col::new("x", Elem::Num), Col::new("y", Elem::Bits)];
const TINY_O_COLS: [Col; 1] = [Col::new("c", Elem::Id)];

const TINY_BLOCKS: [Block; 1] = [Block {
    name: "a",
    cols: &TINY_A_COLS,
    rows: Rows::Fixed(1),
}];

const TINY: Schema = Schema {
    name: "t",
    version: 1,
    blocks: &TINY_BLOCKS,
    options: Block {
        name: "o",
        cols: &TINY_O_COLS,
        rows: Rows::Max(4),
    },
    hidden: false,
};

/// The bytes 22 lists for `TINY`, written out by hand.
fn tiny_bytes() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"gxenc/3\0");
    b.extend_from_slice(&[1, 0, 0, 0, b't']); // name
    b.extend_from_slice(&[1, 0, 0, 0]); // version
    b.push(0); // hidden
    b.extend_from_slice(&[1, 0, 0, 0]); // one state block
    // block "a": 2 cols ("x": Num, "y": Bits; no row reference, tag 0), fixed 1
    b.extend_from_slice(&[1, 0, 0, 0, b'a', 2, 0]);
    b.extend_from_slice(&[1, 0, 0, 0, b'x', 0, 0]);
    b.extend_from_slice(&[1, 0, 0, 0, b'y', 1, 0]);
    b.extend_from_slice(&[0, 1, 0]);
    // options "o": 1 col ("c": Id; none), max 4
    b.extend_from_slice(&[1, 0, 0, 0, b'o', 1, 0]);
    b.extend_from_slice(&[1, 0, 0, 0, b'c', 2, 0]);
    b.extend_from_slice(&[1, 4, 0]);
    b
}

fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[test]
fn the_hash_is_fnv1a_over_the_documented_bytes() {
    assert_eq!(HASH_FORMAT, b"gxenc/3\0");
    assert_eq!(TINY.hash(), fnv1a(&tiny_bytes()));
    assert_eq!(TINY.hash(), 0x4bfc_4948_7f05_cb54, "the test vector");
}

/// `rows/1`'s digest: a net header written for it carries this. A change
/// here is a new encoder version, never an edit of this number alone; the
/// one exception was the hash format's bump to `gxenc/3` (row references), which
/// moved it from `0x36c6c0e08873293c` at the same version 3. Version 4
/// (`0x9567b81ca9dcaef7` at version 3) types its relative seats as row
/// references into `seats`, every cell unchanged.
#[test]
fn the_reference_encoder_hash_is_pinned() {
    assert_eq!(ROWS_1.version, 4);
    assert_eq!(ROWS_1.hash(), 0x8f25_95e0_fb2e_f216);
    assert_eq!(ROWS_1.check(), Ok(()));
}

#[test]
fn every_hashed_field_changes_the_hash() {
    let base = TINY.hash();
    static COLS_MORE: [Col; 3] = [
        Col::new("x", Elem::Num),
        Col::new("y", Elem::Bits),
        Col::new("z", Elem::Num),
    ];
    static COLS_SWAPPED: [Col; 2] = [Col::new("y", Elem::Bits), Col::new("x", Elem::Num)];
    static COLS_RENAMED: [Col; 2] = [Col::new("x", Elem::Num), Col::new("q", Elem::Bits)];
    static COLS_RETYPED: [Col; 2] = [Col::new("x", Elem::Num), Col::row("y", "a")];
    static OPT_MORE: [Col; 2] = [Col::new("c", Elem::Id), Col::new("d", Elem::Id)];

    static BLOCKS_WIDTH: [Block; 1] = [Block {
        cols: &COLS_MORE,
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS_ROWS: [Block; 1] = [Block {
        rows: Rows::Max(1),
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS_SWAPPED: [Block; 1] = [Block {
        cols: &COLS_SWAPPED,
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS_RENAMED: [Block; 1] = [Block {
        cols: &COLS_RENAMED,
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS_RETYPED: [Block; 1] = [Block {
        cols: &COLS_RETYPED,
        ..TINY_BLOCKS[0]
    }];
    static BLOCKS_NAME: [Block; 1] = [Block {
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
            blocks: &BLOCKS_WIDTH,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS_ROWS,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS_SWAPPED,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS_RENAMED,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS_RETYPED,
            ..TINY
        },
        Schema {
            blocks: &BLOCKS_NAME,
            ..TINY
        },
        Schema {
            blocks: &[],
            ..TINY
        },
        Schema {
            options: Block {
                cols: &OPT_MORE,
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
    let total: usize = s.blocks.iter().map(|b| b.width() * b.rows.max()).sum();
    assert_eq!(s.cells(), total);
    assert_eq!(s.offset(0), 0);
    assert_eq!(s.offset(1), s.blocks[0].width() * s.blocks[0].rows.max());
    assert_eq!(s.block("objects"), Some(2));
    assert_eq!(s.option_cells(3), 3 * s.options.width());
}

#[test]
fn a_malformed_schema_is_refused() {
    static DUP: [Block; 2] = [TINY_BLOCKS[0], TINY_BLOCKS[0]];
    static ZERO_W: [Block; 1] = [Block {
        cols: &[],
        ..TINY_BLOCKS[0]
    }];
    static ZERO_ROWS: [Block; 1] = [Block {
        rows: Rows::Fixed(0),
        ..TINY_BLOCKS[0]
    }];
    static EMPTY_COL: [Col; 1] = [Col::new("", Elem::Num)];
    static BAD_EMPTY_COL: [Block; 1] = [Block {
        cols: &EMPTY_COL,
        ..TINY_BLOCKS[0]
    }];
    static DUP_COL: [Col; 2] = [Col::new("x", Elem::Num), Col::new("x", Elem::Bits)];
    static BAD_DUP_COL: [Block; 1] = [Block {
        cols: &DUP_COL,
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
            blocks: &BAD_EMPTY_COL,
            ..TINY
        }
        .check()
        .is_err()
    );
    assert!(
        Schema {
            blocks: &BAD_DUP_COL,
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
