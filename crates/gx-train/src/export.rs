//! Export: rounded weights to a `gxnet/2` `mlp/1` file with its `GOLD`,
//! and the agreement report of a float pass against the loaded integer net.
//!
//! Design: the nets plan's trainer section ("export with
//! `gx_infer::file::write` and `GOLD`, load it back and run the kit");
//! module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`export`] writes `mlp/1`'s seven layers (the pool and context shifts,
//! then each [`Quant`] layer's bytes) under a header that pins front end 1,
//! `rows/2` by name and schema hash, a `value` head of `seats` cells and a
//! `policy` head; loads that file through `gx_infer::load`; takes the
//! kit's golden digests of the integer model (`gx_infer::kit::gold`, so the
//! binary installs the checking allocator); and writes the file again with
//! them as its `GOLD` section. The same weights give the same bytes on any
//! machine and level.

use crate::input::Input;
use crate::net::{self, Config, Target, Work};
use crate::param::Params;
use crate::quant::Quant;
use crate::{Error, finite};
use gx_encode::Registry;
use gx_encode::rows::ROWS_2;
use gx_infer::file::{Archs, Spec, write};
use gx_infer::mlp::net::{NAME, SHAPES};
use gx_infer::mlp::{ENCODER, FRONT, MlpArch};
use gx_infer::model::{HeadSpec, ModelInfo, Norm, Shape, Unit, most};
use gx_infer::{Loaded, Model, Obs, Out, POT, Scratch};
use gx_simd::Level;

/// `q`'s net file, `gold` its `GOLD` when given.
fn file(q: &Quant, c: &Config, name: &str, seats: u8, gold: Option<[u64; 2]>) -> Vec<u8> {
    let head = |name: &str, shape, len, unit, norm| HeadSpec {
        name: name.to_owned(),
        shape,
        len,
        unit,
        norm,
    };
    let info = ModelInfo {
        name: name.to_owned(),
        arch: NAME.to_owned(),
        major: 1,
        front: FRONT,
        digest: 0,
        encoder: ENCODER.to_owned(),
        encoder_hash: ROWS_2.hash(),
        vocab: None,
        heads: vec![
            head("value", Shape::Seat, seats.into(), Unit::Pot, Norm::Shares),
            head(
                "policy",
                Shape::Option,
                most(ROWS_2.options.rows),
                Unit::Logit,
                Norm::None,
            ),
        ],
        exact: true,
        scratch: 0,
        gold,
    };
    let shifts: Vec<u8> = [u32::from(c.pool), u32::from(c.ctx)]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let mut bytes = vec![shifts];
    bytes.extend(q.layers.iter().map(|l| l.bytes()));
    let layers: Vec<(u8, u32, u32, &[u8])> = SHAPES
        .iter()
        .zip(&bytes)
        .map(|(&(kind, k, n), b)| (kind, k, n, &b[..]))
        .collect();
    write(&Spec {
        info: &info,
        layers: &layers,
        extra: &[],
    })
}

/// Loads net file `b` as `mlp/1` at `level`, through the one loader.
pub fn load(b: &[u8], level: Level) -> Result<Loaded, Error> {
    let mut archs = Archs::builtin();
    if archs.register(Box::new(MlpArch { level })).is_err() {
        return Err(Error::Input("mlp registered twice"));
    }
    gx_infer::load(b, &Registry::builtin(), &archs)
        .map_err(|_| Error::Input("the exported net does not load"))
}

/// `q` as a `gxnet/2` `mlp/1` file named `name`, its `value` head over
/// `seats` seat rows (1 to 8), with the integer model's golden digests as
/// its `GOLD` (module doc).
pub fn export(q: &Quant, c: &Config, name: &str, seats: u8) -> Result<Vec<u8>, Error> {
    if !(1..=8).contains(&seats) {
        return Err(Error::Input("a value head of 1 to 8 seats"));
    }
    let m = load(&file(q, c, name, seats, None), Level::SCALAR)?;
    let gold = gx_infer::kit::gold(m.as_ref(), &ROWS_2)
        .map_err(|_| Error::Input("the integer net failed a fixed observation"))?;
    Ok(file(q, c, name, seats, Some(gold)))
}

/// How a float pass agrees with the integer net, over a set of
/// observations.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Agreement {
    /// Observations compared.
    pub observations: u32,
    /// Seat rows whose shares were compared.
    pub shares: u32,
    /// The largest share difference, in [`POT`] units.
    pub share_max: f64,
    /// The mean share difference, in [`POT`] units.
    pub share_mean: f64,
    /// Observations with options compared.
    pub decisions: u32,
    /// Those whose policy argmax (the first largest) is the same option.
    pub argmax_same: u32,
}

impl core::fmt::Display for Agreement {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{} observations: shares max {:.1} mean {:.2} of {POT} over {} rows; policy argmax {}/{}",
            self.observations,
            self.share_max,
            self.share_mean,
            self.shares,
            self.argmax_same,
            self.decisions
        )
    }
}

/// The index of the first largest value.
fn first_max<T: PartialOrd + Copy>(x: &[T]) -> usize {
    (0..x.len()).fold(0, |b, i| if x[i] > x[b] { i } else { b })
}

/// The float pass of `p` (through the integer layers of `Quant::new(p)` when
/// `quant`) against model `m` (an `mlp/1` net) over `xs`: every seat row's
/// share and every decision's policy argmax.
pub fn agreement(
    lv: Level,
    c: &Config,
    p: &Params,
    quant: bool,
    m: &dyn Model,
    xs: &[Obs<'_>],
) -> Result<Agreement, Error> {
    let info = m.info();
    let (seats, pol) = (info.heads[0].len, info.offset(1));
    let q = if quant { Some(Quant::new(p)?) } else { None };
    let (mut s, mut w) = (Scratch::new(info), Work::default());
    let mut cells = vec![0; info.out_cells()];
    let (mut a, mut sum) = (Agreement::default(), 0.0);
    for x in xs {
        let input = Input::new(x, usize::from(seats))?;
        let t = Target::default();
        match &q {
            Some(q) => net::forward_quant(lv, c, q, &input, &t, &mut w)?,
            None => net::forward(lv, c, p, &input, &t, &mut w)?,
        };
        finite("shares", &w.shares)?;
        m.eval(x, info.all(), &mut s, &mut Out { cells: &mut cells })
            .map_err(|_| Error::Input("the integer net refused an observation"))?;
        for (&f, &v) in w.shares.iter().zip(&cells) {
            let d = (f64::from(f) * f64::from(POT) - f64::from(v)).abs();
            a.share_max = a.share_max.max(d);
            sum += d;
            a.shares += 1;
        }
        let n = usize::from(x.n);
        if n > 0 {
            a.decisions += 1;
            let same = first_max(&w.policy[..n]) == first_max(&cells[pol..pol + n]);
            a.argmax_same += u32::from(same);
        }
        a.observations += 1;
    }
    a.share_mean = sum / f64::from(a.shares.max(1));
    Ok(a)
}
