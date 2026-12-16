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
use crate::input::{Input, UNIT_LUT};
use crate::param::{Layer, Params};
use core::f64::consts::LN_2;
use gx_infer::mlp::{Dense, Table};
use gx_simd::f32::{self as fk, RequantOut};
use gx_simd::{Level, MAX_PRODUCT};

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
    fk::quantize_i8_deq(Level::detect(), e, step, &mut w, deq.table_mut(t))?;
    let table = Table::from_parts(w.clone(), rows, width, mult).map_err(Error::Input)?;
    Ok((w, table))
}

/// Refreshes table `t` of `p` in place into `(w, tbl)` and `deq`.
/// When `active_rows` is `Some`, only rows in `active_rows` have ever been
/// non-zero (untouched rows remain `0` in `w` and `0.0` in `deq`).
fn refresh_table(
    lv: Level,
    p: &Params,
    t: usize,
    s: f64,
    (w, tbl): &mut (Vec<i8>, Table),
    deq: &mut Params,
    active_rows: Option<&[usize]>,
) -> Result<(), Error> {
    let (rows, width) = p.dims.tables()[t];
    if rows == 0 {
        w.clear();
        return Ok(());
    }
    let e = p.table(t);
    let amax = match active_rows {
        Some(act) => act
            .iter()
            .flat_map(|&r| &e[r * width..(r + 1) * width])
            .fold(0.0f32, |a, &v| a.max(v.abs())),
        None => e.iter().fold(0.0f32, |a, &v| a.max(v.abs())),
    };
    let most = f64::from(Table::MAX_MULT);
    let mult = (f64::from(amax) / s).ceil().clamp(1.0, most) as i32;
    let step = table_step(mult, s);
    w.resize(e.len(), 0);
    let deq_t = deq.table_mut(t);
    if let Some(act) = active_rows {
        for &r in act {
            let lo = r * width;
            let hi = lo + width;
            fk::quantize_i8_deq(lv, &e[lo..hi], step, &mut w[lo..hi], &mut deq_t[lo..hi])?;
        }
    } else {
        fk::quantize_i8_deq(lv, e, step, w, deq_t)?;
    }
    tbl.update(w, rows, width, mult).map_err(Error::Input)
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
    /// Quantised `u7` input buffer (reused directly by [`Quant::act_stacked_from_xu`]).
    pub xu: Vec<u8>,
    acc: Vec<i32>,
    out: Vec<u8>,
}

/// Output buffers for [`Quant::act_stacked`] and [`Quant::act_stacked_from_xu`].
pub struct StackedOut<'a> {
    /// Dequantised float activations `u7 / 127.0`.
    pub y: &'a mut [f32],
    /// Straight-through clamp mask.
    pub mask: &'a mut [bool],
    /// Optional integer-valued float activations `u7 as f32` (resized to match).
    pub ints: Option<&'a mut Vec<f32>>,
}

/// Computes `(mult, shift, scale, bias_lim)` for dense layer `i` of `p`.
fn layer_quant_params(p: &Params, i: usize) -> (i32, u8, f64, f64) {
    let (k, _) = p.dims.dense()[i];
    let l = LAYER_ORDER[i];
    let (w_src, _) = p.layer(l);
    let amax = f64::from(w_src.iter().fold(0.0f32, |a, &v| a.max(v.abs())));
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
    (mult, shift, s, lim)
}

impl Quant {
    /// The float weights `p` rounded, layer by layer.
    pub fn new(p: &Params) -> Result<Quant, Error> {
        crate::finite("weights", &p.data)?;
        let lv = Level::detect();
        let (mut layers, mut deq) = (Vec::new(), Params::zeros_of(p.dims));
        for (i, &(k, n)) in p.dims.dense().iter().enumerate() {
            let l = LAYER_ORDER[i];
            let (w_src, b) = p.layer(l);
            let (mult, shift, s, lim) = layer_quant_params(p, i);
            let mut w = vec![0i8; w_src.len()];
            let (dw, db) = deq.layer_mut(l);
            fk::quantize_i8_deq(lv, w_src, s, &mut w, dw)?;
            let bias: Vec<i32> = b
                .iter()
                .map(|&v| (f64::from(v) * WMAX / s).round().clamp(-lim, lim) as i32)
                .collect();
            db.iter_mut()
                .zip(&bias)
                .for_each(|(d, &q)| *d = (f64::from(q) * s / WMAX) as f32);
            let dense =
                Dense::from_parts(&w, bias.clone(), k, n, mult, shift).map_err(Error::Input)?;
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

    fn refresh_layer_slices(
        lv: Level,
        p: &Params,
        i: usize,
        ql: &mut QLayer,
        dw: &mut [f32],
        db: &mut [f32],
    ) -> Result<(), Error> {
        let (w_src, b_src) = p.layer(LAYER_ORDER[i]);
        let (mult, shift, s, lim) = layer_quant_params(p, i);
        fk::quantize_i8_deq(lv, w_src, s, &mut ql.w, dw)?;
        for ((q, d), &v) in ql.bias.iter_mut().zip(db.iter_mut()).zip(b_src) {
            let qi = (f64::from(v) * WMAX / s).round().clamp(-lim, lim) as i32;
            *q = qi;
            *d = (f64::from(qi) * s / WMAX) as f32;
        }
        ql.mult = mult;
        ql.shift = shift;
        ql.scale = s;
        ql.dense
            .update(&ql.w, &ql.bias, mult, shift)
            .map_err(Error::Input)
    }

    /// Refreshes dense layer `i` of `p` into `(ql, dw, db)` without touching
    /// other layers (used for parallel multi-layer `Quant` refresh).
    pub fn refresh_layer_into(
        lv: Level,
        p: &Params,
        i: usize,
        ql: &mut QLayer,
        dw: &mut Vec<f32>,
        db: &mut Vec<f32>,
    ) -> Result<(), Error> {
        let (w_src, b_src) = p.layer(LAYER_ORDER[i]);
        dw.resize(w_src.len(), 0.0);
        db.resize(b_src.len(), 0.0);
        Self::refresh_layer_slices(lv, p, i, ql, dw, db)
    }

    /// Re-quantises `p` in place, reusing every layer, packed weight, table
    /// and dequantised buffer when `p.dims == self.deq.dims`.
    pub fn refresh(&mut self, p: &Params) -> Result<(), Error> {
        self.refresh_at(Level::detect(), p, true, None)
    }

    /// Re-quantises `p` in place at SIMD level `lv`, optionally skipping the
    /// finiteness scan (when the caller just verified `p` is finite) and
    /// restricting card-table refreshes to `active_tables` rows.
    pub fn refresh_at(
        &mut self,
        lv: Level,
        p: &Params,
        check_finite: bool,
        active_tables: Option<[&[usize]; 2]>,
    ) -> Result<(), Error> {
        if self.deq.dims != p.dims {
            *self = Quant::new(p)?;
            return Ok(());
        }
        if check_finite {
            crate::finite("weights", &p.data)?;
        }
        for (i, &l) in LAYER_ORDER.iter().enumerate().take(p.dims.dense().len()) {
            let (dw, db) = self.deq.layer_mut(l);
            Self::refresh_layer_slices(lv, p, i, &mut self.layers[i], dw, db)?;
        }
        let s_obj = self.layers[Layer::Obj as usize].scale;
        let s_opt = self.layers[Layer::Option as usize].scale;
        let [t_cards, t_opts] = &mut self.tables;
        let (act0, act1) = active_tables.map_or((None, None), |[a0, a1]| (Some(a0), Some(a1)));
        refresh_table(lv, p, CARDS, s_obj, t_cards, &mut self.deq, act0)?;
        refresh_table(lv, p, OPTS, s_opt, t_opts, &mut self.deq, act1)?;
        Ok(())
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
        sc.xu.resize(x.len(), 0);
        fk::to_u7(lv, x, &mut sc.xu)?;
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
        sc.out.resize(sc.acc.len(), 0);
        let req = RequantOut {
            out_u8: &mut sc.out,
            y,
            mask,
            ints: None,
        };
        fk::requant_act(lv, &sc.acc, q.mult, q.shift, req)?;
        Ok(())
    }

    /// Like [`Quant::act_with`], over `m` stacked rows across multiple samples
    /// with optional card-table additions invoked via `add_tables(&mut acc)`
    /// and optional integer `u7 -> f32` activations written directly into `out.ints`.
    pub fn act_stacked(
        &self,
        lv: Level,
        l: Layer,
        (x, m): (&[f32], usize),
        out: StackedOut<'_>,
        sc: &mut QScratch,
        add_tables: impl FnOnce(&mut [i32]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if logit(l as usize) {
            return Err(Error::Input("a logit layer has no clamp"));
        }
        sc.xu.resize(x.len(), 0);
        fk::to_u7(lv, x, &mut sc.xu)?;
        self.act_stacked_from_xu(lv, l, m, out, sc, add_tables)
    }

    /// Like [`Quant::act_stacked`], reading `u7` byte inputs directly from `sc.xu`
    /// (zero `f32 -> u7` conversion).
    pub fn act_stacked_from_xu(
        &self,
        lv: Level,
        l: Layer,
        m: usize,
        out: StackedOut<'_>,
        sc: &mut QScratch,
        add_tables: impl FnOnce(&mut [i32]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if logit(l as usize) {
            return Err(Error::Input("a logit layer has no clamp"));
        }
        let q = self.layer(l);
        sc.acc.resize(m * self.deq.dims.dense()[l as usize].1, 0);
        q.dense.acc(lv, &sc.xu, m, &mut sc.acc)?;
        add_tables(&mut sc.acc)?;
        sc.out.resize(sc.acc.len(), 0);
        let ints = out.ints.map(|v| {
            v.resize(sc.acc.len(), 0.0);
            v.as_mut_slice()
        });
        let req = RequantOut {
            out_u8: &mut sc.out,
            y: out.y,
            mask: out.mask,
            ints,
        };
        fk::requant_act(lv, &sc.acc, q.mult, q.shift, req)?;
        Ok(())
    }

    /// Like [`Quant::logits_with`], reading the `u7` outputs left in `sc.out`
    /// by the immediately preceding clamped layer (zero `to_u7` conversion).
    pub fn logits_from_last_u8(
        &self,
        lv: Level,
        l: Layer,
        m: usize,
        z: &mut [f32],
        sc: &mut QScratch,
    ) -> Result<(), Error> {
        if !logit(l as usize) {
            return Err(Error::Input("a clamped layer has no logit"));
        }
        let q = self.layer(l);
        sc.acc.resize(m * self.deq.dims.dense()[l as usize].1, 0);
        q.dense.acc(lv, &sc.out, m, &mut sc.acc)?;
        let f = (LN_2 / two(q.shift)) as f32;
        z.iter_mut()
            .zip(&sc.acc)
            .for_each(|(z, &a)| *z = a as f32 * f);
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

/// `x`'s activations as integers (`v`, not `v / 127`) into `out`: sums of
/// them are exact in `f32` below `2^24`.
pub fn ints(x: &[f32], out: &mut Vec<f32>) {
    ints_at(Level::SCALAR, x, out);
}

/// Like [`ints`], vectorised at SIMD level `lv`.
pub fn ints_at(lv: Level, x: &[f32], out: &mut Vec<f32>) {
    out.resize(x.len(), 0.0);
    let _ = fk::to_u7_f32(lv, x, out);
}

/// The integer `narrow` of exact integer sums `x`: `y = clamp(x >> shift,
/// 0, 127) / 127`, `mask` where `0 < x < 127 * 2^shift`, as the float
/// `narrow` masks.
pub fn narrow(x: &[f32], shift: u8, y: &mut [f32], mask: &mut [bool]) {
    let top = 127i64 << shift;
    for ((y, mk), &v) in y.iter_mut().zip(mask.iter_mut()).zip(x) {
        let n = v as i64;
        *mk = n > 0 && n < top;
        *y = UNIT_LUT[(n >> shift).clamp(0, 127) as usize];
    }
}
