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

fn quant_dense_into(
    lv: Level,
    p: &Mlp3Params,
    (span, kind, has_table): (DenseSpan, DenseKind, bool),
    (w, bias): (&mut [i8], &mut [i32]),
    (dw, db): (&mut [f32], &mut [f32]),
) -> Result<(i32, u8, f64), Error> {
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
    fk::quantize_i8_deq(lv, w_src, scale, w, dw)?;
    for ((q, d), &v) in bias.iter_mut().zip(db.iter_mut()).zip(b_src) {
        let qi = (f64::from(v) * WMAX / scale).round().clamp(-lim, lim) as i32;
        (*q, *d) = (qi, (f64::from(qi) * scale / WMAX) as f32);
    }
    Ok((mult, shift, scale))
}

fn quant_dense(
    lv: Level,
    p: &Mlp3Params,
    spec: (DenseSpan, DenseKind, bool),
    deq: &mut Mlp3Params,
) -> Result<QDense, Error> {
    let span = spec.0;
    let (mut w, mut bias) = (vec![0i8; span.w.len], vec![0i32; span.b.len]);
    let (mult, shift, scale) =
        quant_dense_into(lv, p, spec, (&mut w, &mut bias), deq.dense_mut(span))?;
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

fn refresh_dense(
    lv: Level,
    p: &Mlp3Params,
    spec: (DenseSpan, DenseKind, bool),
    qd: &mut QDense,
    deq: &mut Mlp3Params,
) -> Result<(), Error> {
    let (mult, shift, scale) = quant_dense_into(
        lv,
        p,
        spec,
        (&mut qd.w, &mut qd.bias),
        deq.dense_mut(spec.0),
    )?;
    (qd.mult, qd.shift, qd.scale) = (mult, shift, scale);
    qd.dense
        .update(&qd.w, &qd.bias, mult, shift)
        .map_err(Error::Input)
}

fn quant_ln_into(p: &Mlp3Params, span: LnSpan, ln: &mut LayerNorm, deq: &mut Mlp3Params) {
    let (scale, lim) = (WMAX * LN_Q8 as f64, 1_000_000_000.0);
    let qv = |src: &[f32], dst: &mut [f32], out: &mut Vec<i32>| {
        out.resize(src.len(), 0);
        for ((&v, d), q) in src.iter().zip(dst.iter_mut()).zip(out.iter_mut()) {
            let qi = (f64::from(v) * scale).round().clamp(-lim, lim) as i32;
            (*q, *d) = (qi, (f64::from(qi) / scale) as f32);
        }
    };
    let ((g_src, b_src), (dg, db)) = (p.ln(span), deq.ln_mut(span));
    qv(g_src, dg, &mut ln.gamma);
    qv(b_src, db, &mut ln.beta);
}

fn refresh_table(
    lv: Level,
    p: &Mlp3Params,
    (span, rows, width): (Span, usize, usize),
    layer_scale: f64,
    (qt, deq): (&mut QTable, &mut Mlp3Params),
    active: Option<&[usize]>,
) -> Result<(), Error> {
    if rows == 0 {
        qt.w.clear();
        return Ok(());
    }
    let e = p.slice(span);
    let amax = match active {
        Some(act) => act
            .iter()
            .flat_map(|&r| &e[r * width..(r + 1) * width])
            .fold(0.0f32, |a, &v| a.max(v.abs())),
        None => e.iter().fold(0.0f32, |a, &v| a.max(v.abs())),
    };
    let mult = (f64::from(amax) / layer_scale)
        .ceil()
        .clamp(1.0, f64::from(Table::MAX_MULT)) as i32;
    let step = table_step(mult, layer_scale);
    qt.w.resize(e.len(), 0);
    let deq_t = deq.slice_mut(span);
    if let Some(act) = active {
        for &r in act {
            let (lo, hi) = (r * width, (r + 1) * width);
            fk::quantize_i8_deq(lv, &e[lo..hi], step, &mut qt.w[lo..hi], &mut deq_t[lo..hi])?;
        }
    } else {
        fk::quantize_i8_deq(lv, e, step, &mut qt.w, deq_t)?;
    }
    qt.mult = mult;
    qt.table
        .update(&qt.w, rows, width, mult)
        .map_err(Error::Input)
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
        let mut deq = Mlp3Params::zeros_with_obj_dim(cfg, p.obj_dim())?;
        let obj_in = quant_dense(lv, p, (l.obj_in, Requant, cfg.cards > 0), &mut deq)?;
        let seat_enc = quant_dense(lv, p, (l.seat_enc, Requant, false), &mut deq)?;
        let trunk = quant_dense(lv, p, (l.trunk, Requant, false), &mut deq)?;
        let mut ln_trunk = LayerNorm {
            gamma: Vec::new(),
            beta: Vec::new(),
        };
        quant_ln_into(p, l.ln_trunk, &mut ln_trunk, &mut deq);
        let val_head = quant_dense(lv, p, (l.val_head, Value, false), &mut deq)?;
        let opt_enc = quant_dense(lv, p, (l.opt_enc, Requant, cfg.opts > 0), &mut deq)?;
        let pol1 = quant_dense(lv, p, (l.pol1, Requant, false), &mut deq)?;
        let pol_priority = quant_dense(lv, p, (l.pol_priority, Policy, false), &mut deq)?;
        let pol_target = quant_dense(lv, p, (l.pol_target, Policy, false), &mut deq)?;
        let pol_binary = quant_dense(lv, p, (l.pol_binary, Policy, false), &mut deq)?;
        let (mut card_table, mut opt_table) = (QTable::default(), QTable::default());
        let cs = (l.card_table, cfg.cards as usize, cfg.d_obj);
        refresh_table(lv, p, cs, obj_in.scale, (&mut card_table, &mut deq), None)?;
        let os = (l.opt_table, cfg.opts as usize, cfg.d_opt);
        refresh_table(lv, p, os, opt_enc.scale, (&mut opt_table, &mut deq), None)?;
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

    /// Re-quantises `p` in place at SIMD level `lv`, reusing every layer,
    /// packed weight, table, and dequantised buffer when `self.cfg == p.layout.cfg`.
    pub fn refresh_at(
        &mut self,
        lv: Level,
        p: &Mlp3Params,
        check_finite: bool,
        active_tables: Option<[&[usize]; 2]>,
    ) -> Result<(), Error> {
        use DenseKind::{Policy, Requant, Value};
        if self.cfg != p.layout.cfg || self.deq.obj_dim() != p.obj_dim() {
            *self = Self::new(p)?;
            return Ok(());
        }
        if check_finite {
            finite("weights", &p.data)?;
        }
        let (l, cfg, d) = (p.layout, p.layout.cfg, &mut self.deq);
        for (spec, qd) in [
            ((l.obj_in, Requant, cfg.cards > 0), &mut self.obj_in),
            ((l.seat_enc, Requant, false), &mut self.seat_enc),
            ((l.trunk, Requant, false), &mut self.trunk),
            ((l.val_head, Value, false), &mut self.val_head),
            ((l.opt_enc, Requant, cfg.opts > 0), &mut self.opt_enc),
            ((l.pol1, Requant, false), &mut self.pol1),
            ((l.pol_priority, Policy, false), &mut self.pol_priority),
            ((l.pol_target, Policy, false), &mut self.pol_target),
            ((l.pol_binary, Policy, false), &mut self.pol_binary),
        ] {
            refresh_dense(lv, p, spec, qd, d)?;
        }
        quant_ln_into(p, l.ln_trunk, &mut self.ln_trunk, d);
        let (a0, a1) = active_tables.map_or((None, None), |[c, o]| (Some(c), Some(o)));
        let cs = (l.card_table, cfg.cards as usize, cfg.d_obj);
        refresh_table(lv, p, cs, self.obj_in.scale, (&mut self.card_table, d), a0)?;
        let os = (l.opt_table, cfg.opts as usize, cfg.d_opt);
        refresh_table(lv, p, os, self.opt_enc.scale, (&mut self.opt_table, d), a1)
    }

    /// Re-quantises `p` in place at the detected SIMD level with full finiteness check.
    pub fn refresh(&mut self, p: &Mlp3Params) -> Result<(), Error> {
        self.refresh_at(Level::detect(), p, true, None)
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
