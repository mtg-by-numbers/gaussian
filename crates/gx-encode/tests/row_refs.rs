//! A row column names the block it points into (22 "Schema and hash"): the
//! reference is hashed as documented, a malformed one is refused, `rows/1`'s
//! nine row columns name theirs (its relative seats point into `seats`), and
//! the kit fails a reference outside its block's counted rows.

gx_alloc::install!();

use gx_encode::kit::{self, check_row_refs};
use gx_encode::rows::{OBJECT, ROWS_1, Rows1, SEAT};
use gx_encode::schema::{Block, Col, Elem, RowRef, Rows, Schema};
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{EncodeError, Out, SeatEncoder};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const ARMS: [(i32, &str); 2] = [(1, "a"), (2, "b")];
const A_COLS: [Col; 2] = [Col::new("k", Elem::Id), Col::row("r", "b")];
const B_COLS: [Col; 1] = [Col::new("x", Elem::Num)];
const O_COLS: [Col; 2] = [Col::new("kind", Elem::Id), Col::row_by("v", "kind", &ARMS)];
const BLOCKS: [Block; 2] = [
    Block {
        name: "a",
        cols: &A_COLS,
        rows: Rows::Max(2),
    },
    Block {
        name: "b",
        cols: &B_COLS,
        rows: Rows::Max(3),
    },
];
const REFS: Schema = Schema {
    name: "l",
    version: 1,
    blocks: &BLOCKS,
    options: Block {
        name: "o",
        cols: &O_COLS,
        rows: Rows::Max(4),
    },
    hidden: false,
};

fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn s(b: &mut Vec<u8>, x: &str) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    b.extend_from_slice(x.as_bytes());
}

#[test]
fn a_row_reference_is_hashed_as_documented() {
    let mut b = Vec::new();
    b.extend_from_slice(b"gxenc/3\0");
    s(&mut b, "l");
    b.extend_from_slice(&[1, 0, 0, 0, 0, 2, 0, 0, 0]); // version, hidden, blocks
    s(&mut b, "a");
    b.extend_from_slice(&[2, 0]);
    s(&mut b, "k");
    b.extend_from_slice(&[2, 0]); // Id, no row reference
    s(&mut b, "r");
    b.extend_from_slice(&[3, 1]); // Row, to one block
    s(&mut b, "b");
    b.extend_from_slice(&[1, 2, 0]); // max 2
    s(&mut b, "b");
    b.extend_from_slice(&[1, 0]);
    s(&mut b, "x");
    b.extend_from_slice(&[0, 0, 1, 3, 0]);
    s(&mut b, "o");
    b.extend_from_slice(&[2, 0]);
    s(&mut b, "kind");
    b.extend_from_slice(&[2, 0]);
    s(&mut b, "v");
    b.extend_from_slice(&[3, 2]); // Row, by a kind column
    s(&mut b, "kind");
    b.extend_from_slice(&[2, 0, 1, 0, 0, 0]);
    s(&mut b, "a");
    b.extend_from_slice(&[2, 0, 0, 0]);
    s(&mut b, "b");
    b.extend_from_slice(&[1, 4, 0]);
    assert_eq!(REFS.check(), Ok(()));
    assert_eq!(REFS.hash(), fnv1a(&b));
}

#[test]
fn a_changed_row_reference_changes_the_hash() {
    static RETARGET: [Col; 2] = [Col::new("k", Elem::Id), Col::row("r", "a")];
    static ARM_VALUE: [(i32, &str); 2] = [(1, "a"), (3, "b")];
    static ARM_BLOCK: [(i32, &str); 2] = [(1, "b"), (2, "b")];
    static O_VALUE: [Col; 2] = [
        Col::new("kind", Elem::Id),
        Col::row_by("v", "kind", &ARM_VALUE),
    ];
    static O_BLOCK: [Col; 2] = [
        Col::new("kind", Elem::Id),
        Col::row_by("v", "kind", &ARM_BLOCK),
    ];
    static O_ONE: [Col; 2] = [Col::new("kind", Elem::Id), Col::row("v", "a")];
    static RETARGETED: [Block; 2] = [
        Block {
            cols: &RETARGET,
            ..BLOCKS[0]
        },
        BLOCKS[1],
    ];
    let base = REFS.hash();
    let opts = |cols| Schema {
        options: Block {
            cols,
            ..REFS.options
        },
        ..REFS
    };
    let variants = [
        Schema {
            blocks: &RETARGETED,
            ..REFS
        },
        opts(&O_VALUE),
        opts(&O_BLOCK),
        opts(&O_ONE),
    ];
    for (i, v) in variants.iter().enumerate() {
        assert_eq!(v.check(), Ok(()), "variant {i}");
        assert_ne!(v.hash(), base, "variant {i}");
    }
}

#[test]
fn a_malformed_row_reference_is_refused() {
    static ONE_ARM: [(i32, &str); 1] = [(1, "a")];
    static DUP_ARMS: [(i32, &str); 2] = [(1, "a"), (1, "b")];
    static TO_NONE: [(i32, &str); 1] = [(1, "zz")];
    let bad: [(Col, &str); 9] = [
        (Col::new("v", Elem::Row), "a row column names no block"),
        (Col::row("v", "zz"), "a row reference to no state block"),
        (Col::row("v", "o"), "a row reference to no state block"),
        (
            Col {
                to: RowRef::To("a"),
                ..Col::new("v", Elem::Num)
            },
            "a row reference on a column that is no row column",
        ),
        (
            Col::row_by("v", "nope", &ONE_ARM),
            "a row reference's kind column is no id column of its block",
        ),
        (
            Col::row_by("v", "n", &ONE_ARM),
            "a row reference's kind column is no id column of its block",
        ),
        (Col::row_by("v", "kind", &[]), "a row reference of no arms"),
        (Col::row_by("v", "kind", &DUP_ARMS), "two arms of one value"),
        (
            Col::row_by("v", "kind", &TO_NONE),
            "a row reference to no state block",
        ),
    ];
    for (c, want) in bad {
        let cols = [Col::new("kind", Elem::Id), Col::new("n", Elem::Num), c];
        let cols: &'static [Col] = Box::leak(Box::new(cols));
        let s = Schema {
            options: Block {
                cols,
                ..REFS.options
            },
            ..REFS
        };
        assert_eq!(s.check(), Err(want), "{c:?}");
    }
}

#[test]
fn the_reference_encoder_names_each_row_reference() {
    let refs: Vec<_> = (ROWS_1.blocks.iter().chain([&ROWS_1.options]))
        .flat_map(|b| b.cols.iter().map(move |c| (b.name, c)))
        .filter(|(_, c)| c.elem == Elem::Row)
        .map(|(b, c)| (b, c.name, c.to))
        .collect();
    static NAMED: [(i32, &str); 2] = [(SEAT, "seats"), (OBJECT, "objects")];
    assert_eq!(
        refs,
        [
            ("game", "active", RowRef::To("seats")),
            ("game", "priority", RowRef::To("seats")),
            ("seats", "seat", RowRef::To("seats")),
            ("objects", "zone_seat", RowRef::To("seats")),
            ("objects", "owner", RowRef::To("seats")),
            ("objects", "controller", RowRef::To("seats")),
            ("objects", "attached", RowRef::To("objects")),
            (
                "options",
                "subject",
                RowRef::By {
                    by: "subject_kind",
                    arms: &NAMED
                }
            ),
            (
                "options",
                "target",
                RowRef::By {
                    by: "target_kind",
                    arms: &NAMED
                }
            ),
        ]
    );
}

#[test]
fn check_row_refs_reads_counted_rows_and_kinds() {
    // a: 2 rows max; b: 3 rows max.
    let cells = |a: [[i32; 2]; 2]| {
        let mut c = vec![0; REFS.cells()];
        c[..4].copy_from_slice(&[a[0][0], a[0][1], a[1][0], a[1][1]]);
        c
    };
    let ok = |rows: &[u16], c: &[i32], o: &[i32]| check_row_refs(&REFS, rows, c, o);
    // "r" points into b, which counts 2 rows.
    assert_eq!(ok(&[2, 2], &cells([[0, 1], [0, -1]]), &[]), Ok(()));
    assert!(ok(&[2, 2], &cells([[0, 2], [0, 0]]), &[]).is_err());
    assert!(ok(&[2, 2], &cells([[0, 0], [0, -2]]), &[]).is_err());
    // A row past a's count is not read.
    assert_eq!(ok(&[1, 2], &cells([[0, 0], [0, 9]]), &[]), Ok(()));
    let c = cells([[0, 0], [0, 0]]);
    // Option "v": kind 1 points into a (1 row), kind 2 into b (2 rows),
    // any other kind is no row.
    assert_eq!(ok(&[1, 2], &c, &[1, 0, 2, 1, 0, 77, 1, -1]), Ok(()));
    let e = ok(&[1, 2], &c, &[1, 1]).expect_err("a has one row");
    assert_eq!(
        e,
        "o row 0 column v: 1 is neither -1 nor one of the 1 rows of a"
    );
    assert!(ok(&[1, 2], &c, &[0, 0, 2, 2]).is_err());
}

/// `rows/1`, but row 0 of state block `block` holds, in column `col`, the
/// row count of block `to`: one past its last row.
struct Stray {
    block: usize,
    col: &'static str,
    to: usize,
}

impl SeatEncoder for Stray {
    fn schema(&self) -> &Schema {
        &ROWS_1
    }
    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        Rows1.encode(v, out)?;
        let b = &ROWS_1.blocks[self.block];
        let c = b.cols.iter().position(|c| c.name == self.col).unwrap_or(0);
        out.cells[ROWS_1.offset(self.block) + c] = i32::from(out.rows[self.to]);
        Ok(())
    }
    fn encode_options(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        Rows1.encode_options(v, p, out)
    }
}

#[test]
fn the_kit_fails_a_row_reference_past_its_block() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 0..3u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b((100 + i) | i << 24);
        assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    assert_eq!(
        SeatView::new(Board::new(&mut *g, None), 0).object_count(),
        3
    );
    let none = None::<&mut kit::Chars<'_, St, Dv>>;
    kit::check_seat(&Rows1, &mut *g, none, None, 1).unwrap_or_else(|f| panic!("{f:?}"));
    let strays = [
        (
            2,
            "attached",
            2,
            "objects row 0 column attached: 3 is neither -1 nor one of the 3 rows of objects",
        ),
        (
            2,
            "controller",
            1,
            "objects row 0 column controller: 4 is neither -1 nor one of the 4 rows of seats",
        ),
        (
            2,
            "zone_seat",
            1,
            "objects row 0 column zone_seat: 4 is neither -1 nor one of the 4 rows of seats",
        ),
        (
            0,
            "priority",
            1,
            "game row 0 column priority: 4 is neither -1 nor one of the 4 rows of seats",
        ),
        (
            1,
            "seat",
            1,
            "seats row 0 column seat: 4 is neither -1 nor one of the 4 rows of seats",
        ),
    ];
    for (block, col, to, want) in strays {
        let none = None::<&mut kit::Chars<'_, St, Dv>>;
        let e = Stray { block, col, to };
        let f = kit::check_seat(&e, &mut *g, none, None, 1).expect_err("a stray row reference");
        assert_eq!(f.what, want);
    }
}
