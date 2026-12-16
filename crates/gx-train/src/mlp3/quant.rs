//! Quantisation-aware training shadow for `mlp/3`: symmetric `i8` dense layers
//! with `i32` biases and `(mult, shift)` requant scales, Q8 integer LayerNorm,
//! optional `rows/4` hashed card/option tables, and dequantised `f32` weights
//! for straight-through backward passes.

use core::f64::consts::LN_2;

use gx_infer::attn::{LN_Q8, LayerNorm};
use gx_infer::mlp::{Dense, Table};
use gx_infer::mlp3::{Cfg, LAYER_COUNT};
use gx_simd::f32 as fk;
use gx_simd::{Level, MAX_PRODUCT};

use crate::attn::param::{DenseSpan, LnSpan, Span};
use crate::mlp3::param::Mlp3Params;
use crate::quant::{POLICY_SHIFT, POLICY_SHIFT_MIN, table_step};
use crate::{Error, finite};

const WMAX: f64 = 127.0;
const MULT_LIMIT: f64 = 32_768.0;

#[inline]
fn two(shift: u8) -> f64 {
    f64::from_bits((1023 + u64::from(shift)) << 52)
}

#[inline]
fn policy_shift_min(k: usize) -> u8 {
    let need = 2 * MAX_PRODUCT * k as i64;
    (POLICY_SHIFT_MIN..=POLICY_SHIFT)
        .find(|&sh| (i64::from(i32::MAX) >> (POLICY_SHIFT - sh)) > need)
        .unwrap_or(POLICY_SHIFT)
}

#[derive(Clone, Copy)]
enum DenseKind {
    Requant,
    Value,
    Policy,
}

fn scale_for(kind: DenseKind, k: usize, amax: f64) -> (i32, u8, f64) {
    let log_scale = |lo: u8, hi: u8| {
        let s = |sh| WMAX * LN_2 / two(sh);
        let sh = (lo..=hi)
            .rev()
            .find(|&sh| amax <= WMAX * s(sh))
            .unwrap_or(lo);
        (1, sh, s(sh))
    };
    match kind {
        DenseKind::Policy => log_scale(policy_shift_min(k), POLICY_SHIFT),
        DenseKind::Value => log_scale(0, 24),
        DenseKind::Requant => {
            if amax == 0.0 {
                return (1, 1, 0.5);
            }
            for sh in (1..=62).rev() {
                let m = (amax * two(sh) / WMAX).ceil();
                if m < MULT_LIMIT {
                    let m = m.max(1.0);
                    return (m as i32, sh, m / two(sh));
                }
            }
            let m = MULT_LIMIT - 1.0;
            (m as i32, 1, m / 2.0)
        }
    }
}

/// One quantised dense layer of `mlp/3`.
#[derive(Clone, Debug)]
pub struct QDense {
    pub w: Vec<i8>,
    pub bias: Vec<i32>,
    pub mult: i32,
    pub shift: u8,
    pub scale: f64,
    pub dense: Dense,
}

impl QDense {
    /// Serialised `LAYR` payload (`Dense::bytes`).
    pub fn bytes(&self) -> Vec<u8> {
        Dense::bytes(&self.w, &self.bias, self.mult, self.shift)
    }
}

/// Quantised optional `rows/4` hashed card or option table of `mlp/3`.
#[derive(Clone, Debug, Default)]
pub struct QTable {
    pub w: Vec<i8>,
    pub mult: i32,
    pub table: Table,
}

impl QTable {
    /// Serialised `LAYR` payload (`Table::bytes`, empty when `rows == 0`).
    pub fn bytes(&self) -> Vec<u8> {
        if self.w.is_empty() {
            Vec::new()
        } else {
            Table::bytes(&self.w, self.mult)
        }
    }
}

fn quant_dense(
    lv: Level,
    p: &Mlp3Params,
    (span, kind, has_table): (DenseSpan, DenseKind, bool),
    deq: &mut Mlp3Params,
) -> Result<QDense, Error> {
    let (w_src, b_src) = p.dense(span);
    let amax = f64::from(w_src.iter().fold(0.0f32, |a, &v| a.max(v.abs())));
    let (mult, shift, scale) = scale_for(kind, span.k, amax);
    let head = if matches!(kind, DenseKind::Policy) && shift < POLICY_SHIFT {
        i64::from(i32::MAX) >> (POLICY_SHIFT - shift)
    } else {
        i64::from(i32::MAX)
    };
    let tbl = if has_table { Table::HEADROOM } else { 0 };
    let lim = (head - MAX_PRODUCT * span.k as i64 - tbl).max(0) as f64;
    let (mut w, (dw, db)) = (vec![0i8; w_src.len()], deq.dense_mut(span));
    fk::quantize_i8_deq(lv, w_src, scale, &mut w, dw)?;
    let bias: Vec<i32> = db
        .iter_mut()
        .zip(b_src)
        .map(|(d, &v)| {
            let q = (f64::from(v) * WMAX / scale).round().clamp(-lim, lim) as i32;
            *d = (f64::from(q) * scale / WMAX) as f32;
            q
        })
        .collect();
    let dense =
        Dense::from_parts(&w, bias.clone(), span.k, span.n, mult, shift).map_err(Error::Input)?;
    Ok(QDense {
        w,
        bias,
        mult,
        shift,
        scale,
        dense,
    })
}

fn quant_ln(p: &Mlp3Params, span: LnSpan, deq: &mut Mlp3Params) -> LayerNorm {
    let (scale, lim) = (WMAX * LN_Q8 as f64, 1_000_000_000.0);
    let qv = |src: &[f32], dst: &mut [f32]| -> Vec<i32> {
        src.iter()
            .zip(dst.iter_mut())
            .map(|(&v, d)| {
                let q = (f64::from(v) * scale).round().clamp(-lim, lim) as i32;
                *d = (f64::from(q) / scale) as f32;
                q
            })
            .collect()
    };
    let ((g_src, b_src), (dg, db)) = (p.ln(span), deq.ln_mut(span));
    LayerNorm {
        gamma: qv(g_src, dg),
        beta: qv(b_src, db),
    }
}

fn quant_table(
    lv: Level,
    p: &Mlp3Params,
    (span, rows, width): (Span, usize, usize),
    layer_scale: f64,
    deq: &mut Mlp3Params,
) -> Result<QTable, Error> {
    if rows == 0 {
        return Ok(QTable::default());
    }
    let e = p.slice(span);
    let amax = e.iter().fold(0.0f32, |a, &v| a.max(v.abs()));
    let mult = (f64::from(amax) / layer_scale)
        .ceil()
        .clamp(1.0, f64::from(Table::MAX_MULT)) as i32;
    let mut w = vec![0i8; e.len()];
    let step = table_step(mult, layer_scale);
    fk::quantize_i8_deq(lv, e, step, &mut w, deq.slice_mut(span))?;
    let table = Table::from_parts(w.clone(), rows, width, mult).map_err(Error::Input)?;
    Ok(QTable { w, mult, table })
}

/// Complete quantised integer shadow of an `mlp/3` model plus its dequantised
/// float weights for straight-through QAT gradients.
#[derive(Clone, Debug)]
pub struct Mlp3Quant {
    pub cfg: Cfg,
    pub obj_in: QDense,
    pub seat_enc: QDense,
    pub trunk: QDense,
    pub ln_trunk: LayerNorm,
    pub val_head: QDense,
    pub opt_enc: QDense,
    pub pol1: QDense,
    pub pol_priority: QDense,
    pub pol_target: QDense,
    pub pol_binary: QDense,
    pub card_table: QTable,
    pub opt_table: QTable,
    pub deq: Mlp3Params,
}

impl Mlp3Quant {
    /// Quantises all 12 weight/norm/table payloads of `p` into exact integer
    /// layers and their dequantised float shadow.
    pub fn new(p: &Mlp3Params) -> Result<Self, Error> {
        use DenseKind::{Policy, Requant, Value};
        finite("weights", &p.data)?;
        let (lv, l, cfg) = (Level::detect(), p.layout, p.layout.cfg);
        let mut deq = Mlp3Params::zeros(cfg)?;
        let obj_in = quant_dense(lv, p, (l.obj_in, Requant, cfg.cards > 0), &mut deq)?;
        let seat_enc = quant_dense(lv, p, (l.seat_enc, Requant, false), &mut deq)?;
        let trunk = quant_dense(lv, p, (l.trunk, Requant, false), &mut deq)?;
        let ln_trunk = quant_ln(p, l.ln_trunk, &mut deq);
        let val_head = quant_dense(lv, p, (l.val_head, Value, false), &mut deq)?;
        let opt_enc = quant_dense(lv, p, (l.opt_enc, Requant, cfg.opts > 0), &mut deq)?;
        let pol1 = quant_dense(lv, p, (l.pol1, Requant, false), &mut deq)?;
        let pol_priority = quant_dense(lv, p, (l.pol_priority, Policy, false), &mut deq)?;
        let pol_target = quant_dense(lv, p, (l.pol_target, Policy, false), &mut deq)?;
        let pol_binary = quant_dense(lv, p, (l.pol_binary, Policy, false), &mut deq)?;
        let cs = (l.card_table, cfg.cards as usize, cfg.d_obj);
        let card_table = quant_table(lv, p, cs, obj_in.scale, &mut deq)?;
        let os = (l.opt_table, cfg.opts as usize, cfg.d_opt);
        let opt_table = quant_table(lv, p, os, opt_enc.scale, &mut deq)?;
        Ok(Mlp3Quant {
            cfg,
            obj_in,
            seat_enc,
            trunk,
            ln_trunk,
            val_head,
            opt_enc,
            pol1,
            pol_priority,
            pol_target,
            pol_binary,
            card_table,
            opt_table,
            deq,
        })
    }

    /// Serialises the 12 weight, LayerNorm, and table payloads in `mlp/3` `LAYR` order.
    pub fn payloads(&self) -> [Vec<u8>; LAYER_COUNT - 1] {
        [
            self.obj_in.bytes(),
            self.seat_enc.bytes(),
            self.trunk.bytes(),
            LayerNorm::bytes(&self.ln_trunk.gamma, &self.ln_trunk.beta),
            self.val_head.bytes(),
            self.opt_enc.bytes(),
            self.pol1.bytes(),
            self.pol_priority.bytes(),
            self.pol_target.bytes(),
            self.pol_binary.bytes(),
            self.card_table.bytes(),
            self.opt_table.bytes(),
        ]
    }
}
