//! `gx-encode::rows::v2`: the reference encoder `rows/2`.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The
//! reference encoder"); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! `rows/1`'s columns, each block's in its order, then what `rows/1` leaves
//! out: an object's colours and keywords, and the public relations between
//! objects and seats, each as a row reference so a graph or attention model
//! can follow it, and each also counted on the row it points at so a pooled
//! model sees it without following anything.
//!
//! - `seats` adds `attackers` (creatures attacking that seat itself, CR
//!   508.1b) and `targeted` (stack-target entries naming it, CR 601.2c).
//! - `objects` adds `colours` (W U B R G, colourless, multicoloured: bits 0 to
//!   6 of `chars::colours`), `keywords` and `keywords_hi` (bits 0 to 31 and 32
//!   to 47 of the 02-signature keyword list, `gx_view::chars::kw`, in the
//!   order of its `NAMES`), `attack_kind` and `attacks` (what it attacks: a
//!   `seats` row for kind [`SEAT`], an `objects` row for [`OBJECT`], kind 3
//!   when what it attacked left combat, 0 when it is not attacking),
//!   `blocking` (the first attacker it blocks, in block order, CR 509.1a),
//!   `blockers` (creatures blocking it), `stack_index` (0 the top of the
//!   stack, CR 405.2; -1 off the stack) and `targeted` (stack-target entries
//!   naming it).
//! - `targets`, an edge block: one row per target of a stack object, the top
//!   object first and each object's targets in order: `source` (its
//!   `objects` row), `index`, and `kind` and `target` as an option's target
//!   (a `seats` row, an `objects` row, or kind 3: an object that left or that
//!   the seat does not list). An edge block because a stack object has any
//!   number of targets and a seat is a target as often as an object.
//! - options add `attacker`: the `objects` row of the creature a block
//!   option blocks (CR 509.1a), -1 for any other action or an attacker no
//!   longer listed.
//!
//! No hashed inputs: every cell is a fact the seat view gives, as a number.
//! Cost: `rows/1`'s, plus one pass over the combat table's rows in use and
//! one over the stack's targets runs (none outside combat and with an empty
//! stack).

use super::{
    GAME_COLS, MAX_OBJECTS, NAMED_ARMS, OBJECT, OBJECT_COLS, OBJECT_W, OPTION_COLS, OPTION_W, SEAT,
    SEAT_COLS, SEAT_W, game_row, named, object_row, option_row, put, seat_row,
};
use crate::encoder::{EncodeError, Out, SeatEncoder, check_options};
use crate::schema::{Block, Col, Elem, Rows, Schema};
use crate::view::{Named, Pending, SeatView};

/// `a` then `b`, as one column list (`C` must be their total).
const fn cat<const A: usize, const B: usize, const C: usize>(a: [Col; A], b: [Col; B]) -> [Col; C] {
    assert!(A + B == C);
    let mut out = [Col::new("", Elem::Num); C];
    let mut i = 0;
    while i < C {
        out[i] = if i < A { a[i] } else { b[i - A] };
        i += 1;
    }
    out
}

const SEAT2_COLS: [Col; 21] = cat(
    SEAT_COLS,
    [
        Col::new("attackers", Elem::Num),
        Col::new("targeted", Elem::Num),
    ],
);

const ATTACK_ARMS: [(i32, &str); 2] = NAMED_ARMS;

pub(super) const OBJECT2_COLS: [Col; 30] = cat(
    OBJECT_COLS,
    [
        Col::new("colours", Elem::Bits),
        Col::new("keywords", Elem::Bits),
        Col::new("keywords_hi", Elem::Bits),
        Col::new("attack_kind", Elem::Id),
        Col::row_by("attacks", "attack_kind", &ATTACK_ARMS),
        Col::row("blocking", "objects"),
        Col::new("blockers", Elem::Num),
        Col::new("stack_index", Elem::Num),
        Col::new("targeted", Elem::Num),
    ],
);

const TARGET_COLS: [Col; 4] = [
    Col::row("source", "objects"),
    Col::new("index", Elem::Num),
    Col::new("kind", Elem::Id),
    Col::row_by("target", "kind", &NAMED_ARMS),
];

const OPTION2_COLS: [Col; 12] = cat(OPTION_COLS, [Col::row("attacker", "objects")]);

/// The first added column of each block, and the added objects columns.
const SEAT_ATTACKERS: usize = SEAT_W as usize;
const SEAT_TARGETED: usize = SEAT_ATTACKERS + 1;
const OBJ_EXTRA: usize = OBJECT_W as usize;
const ATTACK_KIND: usize = OBJ_EXTRA + 3;
const ATTACKS: usize = OBJ_EXTRA + 4;
const BLOCKING: usize = OBJ_EXTRA + 5;
const BLOCKERS: usize = OBJ_EXTRA + 6;
const OBJ_TARGETED: usize = OBJ_EXTRA + 8;

/// Columns of `rows/2`'s `seats`.
pub const SEAT2_W: u16 = SEAT2_COLS.len() as u16;
/// Columns of `rows/2`'s `objects`.
pub const OBJECT2_W: u16 = OBJECT2_COLS.len() as u16;
/// Columns of `rows/2`'s `targets`.
pub const TARGET_W: u16 = TARGET_COLS.len() as u16;
/// Columns of a `rows/2` option row.
pub const OPTION2_W: u16 = OPTION2_COLS.len() as u16;
/// The most `targets` rows: the targets pool of the widest layout (S/2
/// entries at eight seats), which holds every stack object's targets.
pub const MAX_TARGETS: u16 = (gx_state::store::n8::S / 2) as u16;

pub(super) const BLOCKS: [Block; 4] = [
    Block {
        name: "game",
        cols: &GAME_COLS,
        rows: Rows::Fixed(1),
    },
    Block {
        name: "seats",
        cols: &SEAT2_COLS,
        rows: Rows::Max(crate::view::MAX_SEATS as u16),
    },
    Block {
        name: "objects",
        cols: &OBJECT2_COLS,
        rows: Rows::Max(MAX_OBJECTS),
    },
    Block {
        name: "targets",
        cols: &TARGET_COLS,
        rows: Rows::Max(MAX_TARGETS),
    },
];

/// `rows/2`'s schema.
pub const ROWS_2: Schema = Schema {
    name: "rows/2",
    version: 1,
    blocks: &BLOCKS,
    options: Block {
        name: "options",
        cols: &OPTION2_COLS,
        rows: Rows::Max(gx_core::legal::LIST as u16),
    },
    hidden: false,
};

/// The second reference encoder.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rows2;

/// Cell `col` of row `row` of a block `w` wide.
fn cell(cells: &mut [i32], w: u16, row: usize, col: usize) -> Option<&mut i32> {
    cells.get_mut(row * usize::from(w) + col)
}

impl SeatEncoder for Rows2 {
    fn schema(&self) -> &Schema {
        &ROWS_2
    }

    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        let s = &ROWS_2;
        out.check(s)?;
        let objects = v.object_count();
        if objects > usize::from(MAX_OBJECTS) {
            return Err(EncodeError::Capacity { block: 2 });
        }
        let seats = v.seats().min(crate::view::MAX_SEATS);
        let (game, rest) = out.cells.split_at_mut(s.offset(1));
        let (seat_cells, rest) = rest.split_at_mut(BLOCKS[1].cells());
        let (obj_cells, edge_cells) = rest.split_at_mut(BLOCKS[2].cells());
        put(game, &game_row(v, seats, objects));
        for (r, row) in seat_cells
            .chunks_exact_mut(usize::from(SEAT2_W))
            .take(seats)
            .enumerate()
        {
            let (head, tail) = row.split_at_mut(SEAT_ATTACKERS);
            put(head, &seat_row(&v.seat_facts(r as u8)));
            put(tail, &[0, 0]);
        }
        for (o, row) in v
            .objects()
            .zip(obj_cells.chunks_exact_mut(usize::from(OBJECT2_W)))
        {
            let (head, tail) = row.split_at_mut(OBJ_EXTRA);
            put(head, &object_row(&o));
            let stack = v.stack_index(o.at).map_or(-1, i32::from);
            put(
                tail,
                &[
                    i32::from(o.colours),
                    o.keywords as u32 as i32,
                    (o.keywords >> 32) as u32 as i32,
                    0,
                    -1,
                    -1,
                    0,
                    stack,
                    0,
                ],
            );
        }
        for a in v.attacks() {
            let (kind, at) = named(a.target);
            let row = usize::from(a.attacker);
            if let Some(c) = cell(obj_cells, OBJECT2_W, row, ATTACK_KIND) {
                *c = kind;
            }
            if let Some(c) = cell(obj_cells, OBJECT2_W, row, ATTACKS) {
                *c = at;
            }
            if let Named::Seat(r) = a.target
                && let Some(c) = cell(seat_cells, SEAT2_W, usize::from(r), SEAT_ATTACKERS)
            {
                *c += 1;
            }
        }
        for b in v.blocks() {
            if let Some(c) = cell(obj_cells, OBJECT2_W, usize::from(b.blocker), BLOCKING)
                && *c < 0
            {
                *c = i32::from(b.attacker);
            }
            if let Some(c) = cell(obj_cells, OBJECT2_W, usize::from(b.attacker), BLOCKERS) {
                *c += 1;
            }
        }
        let mut edges = edge_cells.chunks_exact_mut(usize::from(TARGET_W));
        let mut n = 0;
        for t in v.stack_targets() {
            let row = edges.next().ok_or(EncodeError::Capacity { block: 3 })?;
            let (kind, at) = named(t.target);
            put(row, &[i32::from(t.source), i32::from(t.index), kind, at]);
            n += 1;
            let hit = match t.target {
                Named::Object(i) => cell(obj_cells, OBJECT2_W, usize::from(i), OBJ_TARGETED),
                Named::Seat(r) => cell(seat_cells, SEAT2_W, usize::from(r), SEAT_TARGETED),
                _ => None,
            };
            if let Some(c) = hit {
                *c += 1;
            }
        }
        out.set_rows(s, 0, 1)?;
        out.set_rows(s, 1, seats)?;
        out.set_rows(s, 2, objects)?;
        out.set_rows(s, 3, n)?;
        Ok(())
    }

    fn encode_options(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        let o = v.options(p)?;
        let n = o.len();
        if n > ROWS_2.options.rows.max() {
            return Err(EncodeError::Capacity {
                block: BLOCKS.len(),
            });
        }
        check_options(&ROWS_2, n, out)?;
        for (a, row) in o.iter().zip(out.chunks_exact_mut(usize::from(OPTION2_W))) {
            let (head, tail) = row.split_at_mut(usize::from(OPTION_W));
            put(head, &option_row(&a, p));
            let attacker = match a.attacker {
                Named::Object(i) => i32::from(i),
                _ => -1,
            };
            put(tail, &[attacker]);
        }
        Ok(n)
    }
}

const _: () = assert!(SEAT == 1 && OBJECT == 2 && BLOCKERS + 2 == OBJ_TARGETED);
