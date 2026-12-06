//! A sample's input to the net: one observation through `gx-infer`'s `mlp/1`
//! front end, the one inference runs, so trainer drift cannot happen.
//!
//! Design: the nets plan's trainer section ("the same front end as
//! inference"); module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The front end's `u7` features become `v / 127` ([`UNIT`]), and every row
//! reference (an object's pool, an option's objects and seats) is resolved
//! here once, as `mlp/1` resolves it.

use crate::Error;
use gx_encode::rows::ROWS_2;
use gx_infer::mlp::OBJ;
use gx_infer::mlp::front::{self, At};
use gx_infer::model::Obs;

/// The float value of the integer net's 127.
pub const UNIT: f32 = 127.0;

/// One observation, through the front end.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// Listed objects.
    pub objs: usize,
    /// Their features, [`OBJ`] each.
    pub feats: Vec<f32>,
    /// Each one's pool (`front::group`).
    pub groups: Vec<u8>,
    /// Seat rows the value head answers.
    pub seats: usize,
    /// Each seat row's seat id, when in `0..8` (its own pools).
    pub ids: Vec<Option<usize>>,
    /// Each seat row's features, `front::SEAT.len()` each.
    pub seat: Vec<f32>,
    /// The game's features.
    pub game: Vec<f32>,
    /// Option rows.
    pub opts: usize,
    /// Their features, `front::OPTION.len()` each.
    pub opt: Vec<f32>,
    /// Each option's subject, target and attacker objects.
    pub refs: Vec<[Option<usize>; 3]>,
    /// The seat rows each option reads the trunk of: the seat it names and
    /// the viewer's (seat id 0).
    pub opt_seats: Vec<[Option<usize>; 2]>,
}

fn unit(x: &[u8]) -> Vec<f32> {
    x.iter().map(|&v| f32::from(v) / UNIT).collect()
}

impl Input {
    /// Observation `x` of `rows/2`, its value head over its first `seats`
    /// seat rows (the head's length), as `mlp/1` reads it.
    pub fn new(x: &Obs<'_>, seats: usize) -> Result<Input, Error> {
        x.check(&ROWS_2)
            .map_err(|_| Error::Input("an observation outside rows/2"))?;
        let at = At::default();
        let objs = usize::from(x.rows[2]);
        let m = usize::from(x.rows[1]).min(seats);
        let (mut feats, mut groups) = (vec![0; objs * OBJ], vec![0; objs]);
        front::objects(&at, x, objs, &mut feats, &mut groups);
        let mut seat = vec![0; m * front::SEAT.len()];
        for (r, row) in seat
            .as_chunks_mut::<{ front::SEAT.len() }>()
            .0
            .iter_mut()
            .enumerate()
        {
            front::seat(&at, x, r, row);
        }
        let mut game = [0; front::GAME.len()];
        front::game(&at, x, &mut game);
        let opts = usize::from(x.n);
        let mut opt = vec![0; opts * front::OPTION.len()];
        let (mut refs, mut opt_seats) = (Vec::new(), Vec::new());
        for (j, row) in opt
            .as_chunks_mut::<{ front::OPTION.len() }>()
            .0
            .iter_mut()
            .enumerate()
        {
            let r = front::option(x, j, objs, row);
            refs.push([r.subject, r.target, r.attacker]);
            opt_seats.push([r.seat, Some(0)].map(|id| id.and_then(|id| at.seat_row(x, m, id))));
        }
        Ok(Input {
            objs,
            feats: unit(&feats),
            groups,
            seats: m,
            ids: (0..m).map(|r| at.id(x, r)).collect(),
            seat: unit(&seat),
            game: unit(&game),
            opts,
            opt: unit(&opt),
            refs,
            opt_seats,
        })
    }
}
