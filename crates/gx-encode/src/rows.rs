//! `gx-encode::rows`: the reference encoders `rows/1` and, in `rows::v2`,
//! `rows/2` (`rows/1`'s columns, then keywords, colours and relations) and,
//! in `rows::v4`, `rows/4` (`rows/2` with stable card keys).
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("The
//! reference encoder"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A plain baseline for the contract, not a tuned feature set: what a
//! [`SeatView`] gives, written as numbers, one column per fact.
//!
//! - `game` (1 row): turn, step, active and priority seat (relative),
//!   seats, stack size, listed objects.
//! - `seats` (one row per seat, the viewer first, then turn order, a seat
//!   that has left included): relative seat, left, life, counters,
//!   designations, lands played, hand, library and graveyard sizes, mana by
//!   type, commander damage taken.
//! - `objects` (one row per listed object, [`SeatView::objects`] order):
//!   place, zone seat (-1 for a shared zone), card id (0 unknown), owner and
//!   controller (relative), public status, damage, types, power, toughness,
//!   mana value, commander marker, three counter cells, attached-to row (a
//!   row reference into `objects`).
//!
//! A relative seat is a `seats` row number: the view reduces every seat mod
//! the game's seat count, and `seats` writes one row per seat, so `active`,
//! `priority`, `seat`, `zone_seat`, `owner` and `controller` are row
//! references into `seats` ([`crate::schema::RowRef::To`]).
//! - options (one row per legal action): class, subject and target (kind
//!   and value), ability, face, mode, value, topic, decision kind. A
//!   subject or target value is a row reference into `seats` when its kind is
//!   [`SEAT`] and into `objects` when it is [`OBJECT`] ([`crate::schema::RowRef::By`]).
//!
//! No card names or text; a card is its program card id. Cost: one pass
//! over the listed objects for the state, one pass over the legal list for
//! the options, plus a scan of one zone per object an action or an
//! attachment names (the view's zone offset table); rows past a count are
//! zeroed only when the count shrank since the buffer's last encode.

use crate::encoder::{EncodeError, Out, SeatEncoder, check_options};
use crate::schema::{Block, Col, Elem, Rows, Schema};
use crate::view::{Act, Named, Object, Pending, SeatFacts, SeatView};

mod v2;
pub mod v3;
mod v4;
pub use v2::{MAX_TARGETS, OBJECT2_W, OPTION2_W, ROWS_2, Rows2, SEAT2_W, TARGET_W};
pub use v3::{
    ATTACHMENTS3, EdgesV3, EncodedV3, FRONT_V3, GAME3_DIM, GROUPS3, KeysV3, NO_OBJ, NO_SEAT,
    OBJ3_CARDLIB_DIM, OBJ3_DIM, OPT3_DIM, OutV3, PLACES3, PLACES3_6, ROWS_3_NAME, RowsVersion,
    SEAT3_BOARD_POWER, SEAT3_BOARD_RANK, SEAT3_BOARD_TOUGH, SEAT3_CMD_CASTS, SEAT3_CREATURES,
    SEAT3_DIM, SEAT3_LEFT, SEAT3_LIFE, SEAT3_LIFE_RANK, SEAT3_UNTAPPED_LANDS, SEAT3_UNTAPPED_MANA,
    SEATS3, encode_obs_v3, encode_obs_v3_edges, encode_obs_v3_edges_keyed, encode_view_v3,
    encode_view_v3_edges, encode_view_v3_with, encode_view_v3_with_edges,
    encode_view_v3_with_edges_keys, expand_objs_cardlib_obs, expand_objs_cardlib_obs_keyed,
    expand_objs_cardlib_view, expand_objs_cardlib_view_fallback, place_bucket_6, pool_group_3,
    write_view_card_keys,
};
pub use v4::{LIBRARY_CARD, ROWS_4, Rows4, key_options, key_state};

const GAME_COLS: [Col; 7] = [
    Col::new("turn", Elem::Num),
    Col::new("step", Elem::Id),
    Col::row("active", "seats"),
    Col::row("priority", "seats"),
    Col::new("seats", Elem::Num),
    Col::new("stack", Elem::Num),
    Col::new("objects", Elem::Num),
];

const SEAT_COLS: [Col; 19] = [
    Col::row("seat", "seats"),
    Col::new("left", Elem::Bits),
    Col::new("life", Elem::Num),
    Col::new("poison", Elem::Num),
    Col::new("rad", Elem::Num),
    Col::new("energy", Elem::Num),
    Col::new("designations", Elem::Bits),
    Col::new("lands_played", Elem::Num),
    Col::new("hand", Elem::Num),
    Col::new("library", Elem::Num),
    Col::new("graveyard", Elem::Num),
    Col::new("mana_w", Elem::Num),
    Col::new("mana_u", Elem::Num),
    Col::new("mana_b", Elem::Num),
    Col::new("mana_r", Elem::Num),
    Col::new("mana_g", Elem::Num),
    Col::new("mana_c", Elem::Num),
    Col::new("mana_other", Elem::Num),
    Col::new("commander_damage", Elem::Num),
];

const OBJECT_COLS: [Col; 21] = [
    Col::new("place", Elem::Id),
    Col::row("zone_seat", "seats"),
    Col::new("card", Elem::Id),
    Col::new("known", Elem::Bits),
    Col::row("owner", "seats"),
    Col::row("controller", "seats"),
    Col::new("status", Elem::Bits),
    Col::new("damage", Elem::Num),
    Col::new("types", Elem::Bits),
    Col::new("power", Elem::Num),
    Col::new("toughness", Elem::Num),
    Col::new("mana_value", Elem::Num),
    Col::new("commander", Elem::Bits),
    Col::new("counter0_kind", Elem::Id),
    Col::new("counter0_count", Elem::Num),
    Col::new("counter1_kind", Elem::Id),
    Col::new("counter1_count", Elem::Num),
    Col::new("counter2_kind", Elem::Id),
    Col::new("counter2_count", Elem::Num),
    Col::new("more_counters", Elem::Num),
    Col::row("attached", "objects"),
];

/// The `subject_kind` (or `target_kind`) cell value for a seat: the value is
/// a `seats` row (the seat relative to the viewer).
pub const SEAT: i32 = 1;
/// The kind cell value for a listed object: the value is an `objects` row.
pub const OBJECT: i32 = 2;

/// Where a subject or target value points, by its kind cell.
const NAMED_ARMS: [(i32, &str); 2] = [(SEAT, "seats"), (OBJECT, "objects")];

const OPTION_COLS: [Col; 11] = [
    Col::new("class", Elem::Id),
    Col::new("subject_kind", Elem::Id),
    Col::row_by("subject", "subject_kind", &NAMED_ARMS),
    Col::new("target_kind", Elem::Id),
    Col::row_by("target", "target_kind", &NAMED_ARMS),
    Col::new("ability", Elem::Id),
    Col::new("face", Elem::Id),
    Col::new("mode", Elem::Id),
    Col::new("value", Elem::Num),
    Col::new("topic", Elem::Id),
    Col::new("decision_kind", Elem::Id),
];

/// Columns of `game`.
pub const GAME_W: u16 = GAME_COLS.len() as u16;
/// Columns of `seats`.
pub const SEAT_W: u16 = SEAT_COLS.len() as u16;
/// Columns of `objects`.
pub const OBJECT_W: u16 = OBJECT_COLS.len() as u16;
/// Columns of an option row.
pub const OPTION_W: u16 = OPTION_COLS.len() as u16;
/// The most objects `rows/1` lists; more is [`EncodeError::Capacity`].
pub const MAX_OBJECTS: u16 = 512;

const BLOCKS: [Block; 3] = [
    Block {
        name: "game",
        cols: &GAME_COLS,
        rows: Rows::Fixed(1),
    },
    Block {
        name: "seats",
        cols: &SEAT_COLS,
        rows: Rows::Max(crate::view::MAX_SEATS as u16),
    },
    Block {
        name: "objects",
        cols: &OBJECT_COLS,
        rows: Rows::Max(MAX_OBJECTS),
    },
];

/// `rows/1`'s schema.
pub const ROWS_1: Schema = Schema {
    name: "rows/1",
    version: 4,
    blocks: &BLOCKS,
    options: Block {
        name: "options",
        cols: &OPTION_COLS,
        rows: Rows::Max(gx_core::legal::LIST as u16),
    },
    hidden: false,
};

/// The reference encoder.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rows1;

/// The `subject_kind` cell value for a [`Named::NameRange`] option row
/// (CR 201.4, D-AP7): `subject` carries `first = S` and `value` carries
/// `count = U`.
pub const NAME_RANGE: i32 = 5;

fn named(n: Named) -> (i32, i32) {
    match n {
        Named::None => (0, -1),
        Named::Seat(s) => (SEAT, i32::from(s)),
        Named::Object(i) => (OBJECT, i32::from(i)),
        Named::Unlisted => (3, -1),
        Named::Card { card, nth } => (LIBRARY_CARD, i32::from(card) | i32::from(nth) << 16),
        Named::NameRange { first, .. } => (NAME_RANGE, first as i32),
    }
}

/// Writes `vals` into `row`, cell by cell; a short row keeps the rest.
fn put(row: &mut [i32], vals: &[i32]) {
    for (c, &v) in row.iter_mut().zip(vals) {
        *c = v;
    }
}

/// `game`'s row: turn, step, active, priority, seats, stack, objects.
fn game_row(v: &SeatView<'_>, seats: usize, objects: usize) -> [i32; GAME_W as usize] {
    [
        v.turn() as i32,
        i32::from(v.step()),
        i32::from(v.active()),
        i32::from(v.priority()),
        seats as i32,
        v.stack_len() as i32,
        objects as i32,
    ]
}

/// `rows/1`'s `seats` row of one seat.
fn seat_row(f: &SeatFacts) -> [i32; SEAT_W as usize] {
    let m = f.mana.map(i32::from);
    [
        i32::from(f.rel),
        i32::from(f.left),
        f.life,
        i32::from(f.poison),
        i32::from(f.rad),
        i32::from(f.energy),
        i32::from(f.designations),
        i32::from(f.lands_played),
        i32::from(f.hand),
        i32::from(f.library),
        i32::from(f.graveyard),
        m[0],
        m[1],
        m[2],
        m[3],
        m[4],
        m[5],
        i32::from(f.mana_other),
        i32::from(f.commander_damage),
    ]
}

/// `rows/1`'s `objects` row of one listed object.
fn object_row(o: &Object) -> [i32; OBJECT_W as usize] {
    let c = o.counters;
    [
        o.place as i32,
        o.zone_seat.map_or(-1, i32::from),
        i32::from(o.card),
        i32::from(o.known),
        i32::from(o.owner),
        i32::from(o.controller),
        i32::from(o.status),
        i32::from(o.damage),
        i32::from(o.types),
        i32::from(o.power),
        i32::from(o.toughness),
        i32::from(o.mana_value),
        i32::from(o.commander),
        i32::from(c[0].0),
        c[0].1 as i32,
        i32::from(c[1].0),
        c[1].1 as i32,
        i32::from(c[2].0),
        c[2].1 as i32,
        i32::from(o.more_counters),
        o.attached.map_or(-1, i32::from),
    ]
}

/// `rows/1`'s option row of one action of `p`.
fn option_row(a: &Act, p: &Pending<'_>) -> [i32; OPTION_W as usize] {
    let (sk, sv) = named(a.subject);
    let (tk, tv) = named(a.target);
    [
        i32::from(a.class),
        sk,
        sv,
        tk,
        tv,
        i32::from(a.ability),
        i32::from(a.face),
        i32::from(a.mode),
        a.value,
        p.topic as i32,
        p.kind as i32,
    ]
}

impl SeatEncoder for Rows1 {
    fn schema(&self) -> &Schema {
        &ROWS_1
    }

    fn encode(&self, v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        let s = &ROWS_1;
        out.check(s)?;
        let objects = v.object_count();
        if objects > usize::from(MAX_OBJECTS) {
            return Err(EncodeError::Capacity { block: 2 });
        }
        let seats = v.seats().min(crate::view::MAX_SEATS);
        let (game, rest) = out.cells.split_at_mut(s.offset(1));
        let (seat_cells, obj_cells) = rest.split_at_mut(BLOCKS[1].cells());
        put(game, &game_row(v, seats, objects));
        for (r, row) in seat_cells
            .chunks_exact_mut(usize::from(SEAT_W))
            .take(seats)
            .enumerate()
        {
            put(row, &seat_row(&v.seat_facts(r as u8)));
        }
        for (o, row) in v
            .objects()
            .zip(obj_cells.chunks_exact_mut(usize::from(OBJECT_W)))
        {
            put(row, &object_row(&o));
        }
        out.set_rows(s, 0, 1)?;
        out.set_rows(s, 1, seats)?;
        out.set_rows(s, 2, objects)?;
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
        if n > ROWS_1.options.rows.max() {
            return Err(EncodeError::Capacity {
                block: BLOCKS.len(),
            });
        }
        check_options(&ROWS_1, n, out)?;
        for (a, row) in o.iter().zip(out.chunks_exact_mut(usize::from(OPTION_W))) {
            put(row, &option_row(&a, p));
        }
        Ok(n)
    }
}
