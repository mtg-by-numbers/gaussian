//! A sample's input to the net: one observation through `gx-infer`'s `mlp/1`
//! front end, the one inference runs, so trainer drift cannot happen.
//!
//! Design: the nets plan's trainer section ("the same front end as
//! inference"); module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Features are stored compactly as `u7` bytes (`0..=127`) and expanded to
//! `v / 127` ([`UNIT`]) into L1-resident scratch via [`UNIT_LUT`] on the fly,
//! cutting corpus RAM and memory bandwidth by ~4-5x while preserving bit-exact
//! `f32` values.

use crate::Error;
use gx_encode::rows::ROWS_2;
use gx_infer::mlp::OBJ;
use gx_infer::mlp::dims::{Verb, object_key, option_key};
use gx_infer::mlp::front::{self, At};
use gx_infer::model::Obs;

/// The float value of the integer net's 127.
pub const UNIT: f32 = 127.0;

/// Sentinel for an absent object reference in [`Input::refs`].
pub const NO_OBJ: u16 = u16::MAX;

/// Sentinel for an absent seat reference in [`Input::opt_seats`].
pub const NO_SEAT: u8 = u8::MAX;

/// Precomputed `v as f32 / 127.0` for every `u7` feature value `0..=127`.
pub const UNIT_LUT: [f32; 128] = {
    let mut t = [0.0f32; 128];
    let mut i = 0;
    while i < 128 {
        t[i] = (i as f32) / UNIT;
        i += 1;
    }
    t
};

/// Expands `u7` bytes `src` into `dst` via [`UNIT_LUT`].
#[inline]
pub fn expand_u7(src: &[u8], dst: &mut [f32]) {
    for (d, &b) in dst.iter_mut().zip(src) {
        *d = UNIT_LUT[usize::from(b & 0x7f)];
    }
}

/// One observation, through the front end, stored compactly as `u7` bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// Listed objects.
    pub objs: usize,
    /// Their features, [`OBJ`] each (`u7`).
    pub feats: Vec<u8>,
    /// Each one's pool (`front::group`).
    pub groups: Vec<u8>,
    /// Seat rows the value head answers.
    pub seats: usize,
    /// Each seat row's seat id, when in `0..8` (its own pools).
    pub ids: Vec<Option<usize>>,
    /// Each seat row's features, `front::SEAT.len()` each (`u7`).
    pub seat: Vec<u8>,
    /// The game's features (`u7`).
    pub game: [u8; front::GAME.len()],
    /// Option rows.
    pub opts: usize,
    /// Their features, `front::OPTION.len()` each (`u7`).
    pub opt: Vec<u8>,
    /// Each option's subject, target and attacker objects ([`NO_OBJ`] if none).
    pub refs: Vec<[u16; 3]>,
    /// The seat rows each option reads the trunk of: the seat it names and
    /// the viewer's (seat id 0), [`NO_SEAT`] if none.
    pub opt_seats: Vec<[u8; 2]>,
    /// Each object's card key ([`Input::keyed`]; else empty).
    pub keys: Vec<i32>,
    /// The key of the card each option names and what it does to it (as
    /// `keys`).
    pub opt_keys: Vec<(i32, Verb)>,
}

fn opt_obj(r: Option<usize>) -> u16 {
    r.and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v != NO_OBJ)
        .unwrap_or(NO_OBJ)
}

fn opt_seat(r: Option<usize>) -> u8 {
    r.and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v != NO_SEAT)
        .unwrap_or(NO_SEAT)
}

impl Input {
    /// [`Input::new`] of an observation of `rows/4`, with its card keys: what
    /// a net with a card table reads.
    pub fn keyed(x: &Obs<'_>, seats: usize) -> Result<Input, Error> {
        let (mut i, at) = (Input::new(x, seats)?, At::default());
        i.keys = (0..i.objs).map(|o| object_key(&at, x, o)).collect();
        let n = i.objs;
        i.opt_keys = (0..i.opts).map(|j| option_key(&at, x, j, n)).collect();
        Ok(i)
    }

    /// Observation `x` of `rows/2`, its value head over its first `seats`
    /// seat rows (the head's length), as `mlp/1` reads it.
    pub fn new(x: &Obs<'_>, seats: usize) -> Result<Input, Error> {
        x.check(&ROWS_2)
            .map_err(|_| Error::Input("an observation outside rows/2"))?;
        let at = At::default();
        let objs = usize::from(x.rows[2]);
        let m = usize::from(x.rows[1]).min(seats);
        let (mut feats, mut groups) = (vec![0u8; objs * OBJ], vec![0u8; objs]);
        front::objects(&at, x, objs, &mut feats, &mut groups);
        let mut seat = vec![0u8; m * front::SEAT.len()];
        for (r, row) in seat
            .as_chunks_mut::<{ front::SEAT.len() }>()
            .0
            .iter_mut()
            .enumerate()
        {
            front::seat(&at, x, r, row);
        }
        let mut game = [0u8; front::GAME.len()];
        front::game(&at, x, &mut game);
        let opts = usize::from(x.n);
        let mut opt = vec![0u8; opts * front::OPTION.len()];
        let (mut refs, mut opt_seats) = (Vec::with_capacity(opts), Vec::with_capacity(opts));
        for (j, row) in opt
            .as_chunks_mut::<{ front::OPTION.len() }>()
            .0
            .iter_mut()
            .enumerate()
        {
            let r = front::option(x, j, objs, row);
            refs.push([opt_obj(r.subject), opt_obj(r.target), opt_obj(r.attacker)]);
            opt_seats.push(
                [r.seat, Some(0)].map(|id| opt_seat(id.and_then(|id| at.seat_row(x, m, id)))),
            );
        }
        Ok(Input {
            objs,
            feats,
            groups,
            seats: m,
            ids: (0..m).map(|r| at.id(x, r)).collect(),
            seat,
            game,
            opts,
            opt,
            refs,
            opt_seats,
            keys: Vec::new(),
            opt_keys: Vec::new(),
        })
    }
}
