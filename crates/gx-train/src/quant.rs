//! Quantisation-aware training: the float weights rounded to `mlp/1`'s
//! integer layers, and a forward pass that is the integer net's own.
//!
//! Design: the nets plan's trainer section ("quantisation-aware training
//! with the inference clamps"); module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **Units.** An activation of 1.0 is the integer net's 127: a `u7` value
//! `v` is `v / 127`. A layer's weights share one scale `s`: weight `w` is
//! `i8` `round(w / s)` and bias `b` is `i32` `round(127 b / s)`, so the
//! integer sum times `s` is the float pre-activation times 127.
//!
//! **Scales, chosen from the weights alone.** A clamped layer's `s` is its
//! `requant` factor `mult / 2^shift`: the largest `shift` (to 62) whose
//! `mult = ceil(max |w| 2^shift / 127)` stays under `2^15`, so no weight
//! clips. The value layer's logits go to `softmax_q16`, which counts
//! `2^shift` steps a doubling: its `s` is `127 ln 2 / 2^shift`, the largest
//! `shift` to 24 that holds `max |w|`. The policy layer's logits are Q16 by
//! the same rule (`2^16` steps a doubling, [`POLICY_SHIFT`]), so its scale is
//! fixed and a weight past `127 s` clips. Every choice is `f64` arithmetic
//! on the weights, rounded once: the same scales on any machine.
//!
//! **The forward pass is exact.** [`Quant::act`] runs the integer layer
//! (`gx_simd`'s `gemm` and `requant`) on the activations, which stay on the
//! `v / 127` grid, and [`narrow`] shifts exact integer sums, so every
//! activation equals the integer net's. Gradients are straight through:
//! the backward pass runs on the dequantised weights ([`Quant::deq`]) with
//! the masks where the unrounded value lies inside the clamp, and the
//! optimiser moves the float weights.

use crate::Error;
use crate::cards::{self, CARDS, OPTS};
use crate::input::Input;
use crate::param::{Layer, Params};
use core::f64::consts::LN_2;
use gx_infer::mlp::{Dense, Table};
use gx_simd::{Level, MAX_PRODUCT, requant};

/// The policy head's steps a doubling, `2^16`: its logits are Q16, the unit
/// a search's net prior reads them in (`gx_infer::model::LOGIT_SHIFT`).
pub const POLICY_SHIFT: u8 = gx_infer::model::LOGIT_SHIFT;

/// Minimum shift for [`Layer::Policy`]: guarantees `(|acc| << (16 - shift))`
/// stays strictly inside `i32` for `HID = 64` (covers `amax` up to ~174.6).
pub const POLICY_SHIFT_MIN: u8 = 6;
/// The largest size of a quantised weight: `-127..=127`.
const WMAX: f64 = 127.0;

/// The largest policy weight the fixed Q16 scale holds unclipped: `127 s`,
/// about 0.171.
pub const POLICY_MAX: f64 = WMAX * WMAX * LN_2 / 65_536.0;

/// A requant multiplier stays under this.
const MULT_LIMIT: f64 = 32_768.0;

/// One layer, rounded: the integer layer and the scale that maps it back.
#[derive(Clone, Debug)]
pub struct QLayer {
    /// Weights, output by input.
    pub w: Vec<i8>,
    /// Biases.
    pub bias: Vec<i32>,
    /// The `requant` multiplier (1 for a logit layer).
    pub mult: i32,
    /// The `requant` shift, or a logit layer's steps a doubling.
    pub shift: u8,
    /// `s`: an integer sum times `s` is the float sum times 127.
    pub scale: f64,
    dense: Dense,
}

impl QLayer {
    /// The layer's bytes in a net file (`Dense::bytes`).
    pub fn bytes(&self) -> Vec<u8> {
        Dense::bytes(&self.w, &self.bias, self.mult, self.shift)
    }
}

/// Every layer of a net, rounded, and the dequantised weights.
#[derive(Clone, Debug)]
pub struct Quant {
    /// Each layer in [`Layer`] order.
    pub layers: Vec<QLayer>,
    /// The card tables (`crate::cards`' order): weights and the integer table.
    pub tables: [(Vec<i8>, Table); 2],
    /// The rounded weights back in `f32` (`q s` and `bias s / 127`): what
    /// the backward pass multiplies by.
    pub deq: Params,
}

/// What one step of a card table's `i8` is worth in `f32`: its multiplier
/// times the scale `s` of the layer it feeds, over 127.
pub fn table_step(mult: i32, s: f64) -> f64 {
    f64::from(mult) * s / WMAX
}

/// Table `t` of `p`, rounded into `deq`, for a layer of scale `s`: the sum
/// gets `mult * q`, worth `mult q s / 127` in `f32`, with the smallest `mult`
/// that clips no weight.
fn table(p: &Params, t: usize, s: f64, deq: &mut Params) -> Result<(Vec<i8>, Table), Error> {
    let (rows, width) = p.dims.tables()[t];
    if rows == 0 {
        return Ok(Default::default());
    }
    let e = p.table(t);
    let amax = e.iter().fold(0.0f32, |a, &v| a.max(v.abs()));
    let most = f64::from(Table::MAX_MULT);
    let mult = (f64::from(amax) / s).ceil().clamp(1.0, most) as i32;
    let step = table_step(mult, s);
    let mut w = vec![0i8; e.len()];
    for ((q, d), &v) in w.iter_mut().zip(deq.table_mut(t)).zip(e) {
        // Most rows are zero: cards no sample named.
        if v != 0.0 {
            *q = (f64::from(v) / step).round().clamp(-WMAX, WMAX) as i8;
            *d = (f64::from(*q) * step) as f32;
        }
    }
    let table = Table::read(&Table::bytes(&w, mult), rows, width).map_err(Error::Input)?;
    Ok((w, table))
}

/// The smallest policy shift for a layer of `k` inputs: [`POLICY_SHIFT_MIN`],
/// more past 64 so that the widest sum brought to Q16 keeps inside `i32`.
fn policy_shift_min(k: usize) -> u8 {
    let fits = |sh: u8| (MAX_PRODUCT * k as i64) << (POLICY_SHIFT - sh) <= 1 << 30;
    (POLICY_SHIFT_MIN..POLICY_SHIFT)
        .find(|&sh| fits(sh))
        .unwrap_or(POLICY_SHIFT)
}

/// Whether layer `i` (in [`Layer`] order) ends in a logit, not a clamp.
fn logit(i: usize) -> bool {
    i == Layer::Value as usize || i == Layer::Policy as usize
}

/// `2^shift`, exact.
fn two(shift: u8) -> f64 {
    f64::from_bits((1023 + u64::from(shift)) << 52)
}

/// Layer `i`'s (`mult`, `shift`, `s`) for `k` inputs and weights of largest
/// size `amax`.
fn scale(i: usize, k: usize, amax: f64) -> (i32, u8, f64) {
    if i == Layer::Policy as usize {
        let s = |shift| WMAX * LN_2 / two(shift);
        let least = policy_shift_min(k);
        let shift = (least..=POLICY_SHIFT)
            .rev()
            .find(|&sh| amax <= WMAX * s(sh))
            .unwrap_or(least);
        return (1, shift, s(shift));
    }
    if i == Layer::Value as usize {
        let s = |shift| WMAX * LN_2 / two(shift);
        let shift = (0..=24).rev().find(|&sh| amax <= WMAX * s(sh)).unwrap_or(0);
        return (1, shift, s(shift));
    }
    if amax == 0.0 {
        return (1, 1, 0.5);
    }
    for shift in (1..=62).rev() {
        let m = (amax * two(shift) / WMAX).ceil();
        if m < MULT_LIMIT {
            let m = m.max(1.0);
            return (m as i32, shift, m / two(shift));
        }
    }
    let m = MULT_LIMIT - 1.0;
    (m as i32, 1, m / 2.0)
}

/// Reusable buffers for QAT forward calls ([`Quant::act_with`], [`Quant::logits_with`]),
/// avoiding per-layer heap allocations inside the sample loop.
#[derive(Clone, Debug, Default)]
pub struct QScratch {
    xu: Vec<u8>,
    acc: Vec<i32>,
    out: Vec<u8>,
}

impl Quant {
    /// The float weights `p` rounded, layer by layer.
    pub fn new(p: &Params) -> Result<Quant, Error> {
        crate::finite("weights", &p.data)?;
        let (mut layers, mut deq) = (Vec::new(), Params::zeros_of(p.dims));
        for (i, &(k, n)) in p.dims.dense().iter().enumerate() {
            let l = LAYER_ORDER[i];
            let (w, b) = p.layer(l);
            let amax = w.iter().fold(0.0f64, |a, &v| a.max(f64::from(v.abs())));
            let (mult, shift, s) = scale(i, k, amax);
            let head_room = if l == Layer::Policy && shift < POLICY_SHIFT {
                i64::from(i32::MAX) >> (POLICY_SHIFT - shift)
            } else {
                i64::from(i32::MAX)
            };
            let fed = |t: usize, by: Layer| l == by && p.dims.tables()[t].0 > 0;
            let table_room = if fed(CARDS, Layer::Obj) || fed(OPTS, Layer::Option) {
                Table::HEADROOM
            } else {
                0
            };
            let lim = (head_room - MAX_PRODUCT * k as i64 - table_room).max(0) as f64;
            let w: Vec<i8> = w
                .iter()
                .map(|&v| (f64::from(v) / s).round().clamp(-WMAX, WMAX) as i8)
                .collect();
            let bias: Vec<i32> = b
                .iter()
                .map(|&v| (f64::from(v) * WMAX / s).round().clamp(-lim, lim) as i32)
                .collect();
            let (dw, db) = deq.layer_mut(l);
            dw.iter_mut()
                .zip(&w)
                .for_each(|(d, &q)| *d = (f64::from(q) * s) as f32);
            db.iter_mut()
                .zip(&bias)
                .for_each(|(d, &q)| *d = (f64::from(q) * s / WMAX) as f32);
            let dense =
                Dense::read(&Dense::bytes(&w, &bias, mult, shift), k, n).map_err(Error::Input)?;
            layers.push(QLayer {
                w,
                bias,
                mult,
                shift,
                scale: s,
                dense,
            });
        }
        let s = |l: Layer| layers[l as usize].scale;
        let tables = [
            table(p, CARDS, s(Layer::Obj), &mut deq)?,
            table(p, OPTS, s(Layer::Option), &mut deq)?,
        ];
        Ok(Quant {
            layers,
            tables,
            deq,
        })
    }

    /// Each layer's largest float weight in `p`, the weights rounded here, and
    /// its scale, a line a layer.
    pub fn scales(&self, p: &Params) -> String {
        let names = ["obj", "seat", "trunk", "value", "option", "policy"];
        let mut out = "layer scales (float amax -> quant mult/shift):\n".to_owned();
        for ((name, l), q) in names.iter().zip(LAYER_ORDER).zip(&self.layers) {
            let amax = p.layer(l).0.iter().fold(0.0f32, |a, &v| a.max(v.abs()));
            let (mult, shift, scale) = (q.mult, q.shift, q.scale);
            out += &format!(
                "  {name:<6} amax {amax:.5} -> mult {mult:>5} shift {shift:>2} (scale {scale:.3e})\n"
            );
        }
        out
    }

    /// Layer `l`, rounded.
    pub fn layer(&self, l: Layer) -> &QLayer {
        &self.layers[l as usize]
    }

    /// Layer `l`'s integer sums over `m` rows of `x`, into `sc.acc`.
    fn sums_into(
        &self,
        lv: Level,
        l: Layer,
        x: &[f32],
        m: usize,
        sc: &mut QScratch,
    ) -> Result<(), Error> {
        let q = self.layer(l);
        sc.xu.clear();
        sc.xu.reserve(x.len());
        sc.xu.extend(x.iter().map(|&v| to_u7(v)));
        sc.acc.clear();
        sc.acc.resize(m * self.deq.dims.dense()[l as usize].1, 0);
        q.dense.acc(lv, &sc.xu, m, &mut sc.acc)?;
        Ok(())
    }

    /// Clamped layer `l` over `m` rows of `x` as the integer net runs it:
    /// `y` the `requant`ed outputs over 127, `mask` where the product
    /// before rounding lies strictly inside `0..127`.
    pub fn act(
        &self,
        lv: Level,
        l: Layer,
        x: &[f32],
        m: usize,
        y: &mut [f32],
        mask: &mut [bool],
    ) -> Result<(), Error> {
        let mut sc = QScratch::default();
        self.act_with(lv, (l, None), x, m, (y, mask), &mut sc)
    }

    /// Like [`Quant::act`], reusing `sc` across calls, with the rows of the
    /// card table that feeds the layer (`t`: which, and the sample) added.
    pub fn act_with(
        &self,
        lv: Level,
        (l, t): (Layer, Option<(usize, &Input)>),
        x: &[f32],
        m: usize,
        (y, mask): (&mut [f32], &mut [bool]),
        sc: &mut QScratch,
    ) -> Result<(), Error> {
        if logit(l as usize) {
            return Err(Error::Input("a logit layer has no clamp"));
        }
        self.sums_into(lv, l, x, m, sc)?;
        if let Some((t, input)) = t {
            let (d, table) = (&self.deq.dims, &self.tables[t].1);
            let acc = sc.acc.chunks_exact_mut(d.tables()[t].1);
            for (row, acc) in cards::rows(d, t, input).zip(acc) {
                table.add(lv, row, acc)?;
            }
        }
        let q = self.layer(l);
        sc.out.clear();
        sc.out.resize(sc.acc.len(), 0);
        requant(lv, &sc.acc, q.mult, q.shift, &mut sc.out)?;
        let top = 127i64 << q.shift;
        for (((y, mk), &a), &u) in y.iter_mut().zip(mask.iter_mut()).zip(&sc.acc).zip(&sc.out) {
            let v = i64::from(a) * i64::from(q.mult);
            *mk = v > 0 && v < top;
            *y = f32::from(u) / 127.0;
        }
        Ok(())
    }

    /// Logit layer `l` over `m` rows of `x`: the integer net's sums, each
    /// times `ln 2 / 2^shift` (natural log units).
    pub fn logits(
        &self,
        lv: Level,
        l: Layer,
        x: &[f32],
        m: usize,
        z: &mut [f32],
    ) -> Result<(), Error> {
        let mut sc = QScratch::default();
        self.logits_with(lv, l, x, m, z, &mut sc)
    }

    /// Like [`Quant::logits`], reusing `sc` across calls.
    pub fn logits_with(
        &self,
        lv: Level,
        l: Layer,
        x: &[f32],
        m: usize,
        z: &mut [f32],
        sc: &mut QScratch,
    ) -> Result<(), Error> {
        if !logit(l as usize) {
            return Err(Error::Input("a clamped layer has no logit"));
        }
        self.sums_into(lv, l, x, m, sc)?;
        let f = (LN_2 / two(self.layer(l).shift)) as f32;
        z.iter_mut()
            .zip(&sc.acc)
            .for_each(|(z, &a)| *z = a as f32 * f);
        Ok(())
    }
}

/// [`Layer`] by index.
const LAYER_ORDER: [Layer; 6] = [
    Layer::Obj,
    Layer::Seat,
    Layer::Trunk,
    Layer::Value,
    Layer::Option,
    Layer::Policy,
];

/// An activation on the `v / 127` grid back to its `u7`.
/// Uses `round_ties_even` (hardware `vroundss`, no libc `roundf` call);
/// identical to `round` for every value on the `0..=127 / 127` grid.
#[inline(always)]
fn to_u7(v: f32) -> u8 {
    (v * 127.0).round_ties_even().clamp(0.0, 127.0) as u8
}

/// `x`'s activations as integers (`v`, not `v / 127`) into `out`: sums of
/// them are exact in `f32` below `2^24`.
pub fn ints(x: &[f32], out: &mut Vec<f32>) {
    out.clear();
    out.extend(x.iter().map(|&v| f32::from(to_u7(v))));
}

/// The integer `narrow` of exact integer sums `x`: `y = clamp(x >> shift,
/// 0, 127) / 127`, `mask` where `0 < x < 127 * 2^shift`, as the float
/// `narrow` masks.
pub fn narrow(x: &[f32], shift: u8, y: &mut [f32], mask: &mut [bool]) {
    let top = 127i64 << shift;
    for ((y, mk), &v) in y.iter_mut().zip(mask.iter_mut()).zip(x) {
        let n = v as i64;
        *mk = n > 0 && n < top;
        *y = (n >> shift).clamp(0, 127) as f32 / 127.0;
    }
}
