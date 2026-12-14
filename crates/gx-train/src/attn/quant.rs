//! Quantization, `gxnet/2` export (with `GOLD` digests), and `f32`-vs-`i8`
//! agreement measurement for `attn/1`.
//!
//! The 4 `M4` training-only auxiliary heads are dropped on export.

use core::f64::consts::LN_2;

use gx_encode::Registry;
use gx_encode::rows::ROWS_2;
use gx_infer::attn::{
    ENCODER, FRONT, FRONT_NO_FACTS, LAYER_COUNT, LN_Q8, LayerNorm, MAJOR, NAME, write_net,
};
use gx_infer::file::Archs;
use gx_infer::mlp::Dense;
use gx_infer::model::{HeadSpec, ModelInfo, Norm, Shape, Unit, most};
use gx_infer::{Loaded, Model, Obs, Out, POT, Scratch};
use gx_simd::{Level, MAX_PRODUCT};

use crate::attn::AttnTrainCfg;
use crate::attn::input::{AttnTarget, InputV3};
use crate::attn::model::{self, AttnWork};
use crate::attn::param::{AttnParams, DenseSpan, LnSpan};
use crate::export::Agreement;
use crate::quant::{POLICY_SHIFT, POLICY_SHIFT_MIN};
use crate::{Error, finite};

const WMAX: f64 = 127.0;
const MULT_LIMIT: f64 = 32_768.0;

#[inline]
fn two(shift: u8) -> f64 {
    f64::from_bits((1023 + u64::from(shift)) << 52)
}

#[derive(Clone, Copy)]
enum DenseKind {
    Requant,
    Value,
    Policy,
}

fn quant_dense(p: &AttnParams, span: DenseSpan, kind: DenseKind) -> Vec<u8> {
    let (w, b) = p.dense(span);
    let amax = w.iter().fold(0.0f64, |a, &v| a.max(f64::from(v.abs())));
    let (mult, shift, s) = match kind {
        DenseKind::Policy => {
            let s_fn = |sh| WMAX * LN_2 / two(sh);
            let sh = (POLICY_SHIFT_MIN..=POLICY_SHIFT)
                .rev()
                .find(|&sh| amax <= WMAX * s_fn(sh))
                .unwrap_or(POLICY_SHIFT_MIN);
            (1i32, sh, s_fn(sh))
        }
        DenseKind::Value => {
            let s_fn = |sh| WMAX * LN_2 / two(sh);
            let sh = (0..=24)
                .rev()
                .find(|&sh| amax <= WMAX * s_fn(sh))
                .unwrap_or(0);
            (1i32, sh, s_fn(sh))
        }
        DenseKind::Requant => {
            if amax == 0.0 {
                (1i32, 1u8, 0.5)
            } else {
                let mut chosen = (MULT_LIMIT as i32 - 1, 1u8, (MULT_LIMIT - 1.0) / 2.0);
                for sh in (1..=62).rev() {
                    let m = (amax * two(sh) / WMAX).ceil();
                    if m < MULT_LIMIT {
                        let m = m.max(1.0);
                        chosen = (m as i32, sh, m / two(sh));
                        break;
                    }
                }
                chosen
            }
        }
    };

    let head_room = if matches!(kind, DenseKind::Policy) && shift < POLICY_SHIFT {
        i64::from(i32::MAX) >> (POLICY_SHIFT - shift)
    } else {
        i64::from(i32::MAX)
    };
    let lim = (head_room - MAX_PRODUCT * span.k as i64).max(0) as f64;

    let qw: Vec<i8> = w
        .iter()
        .map(|&v| (f64::from(v) / s).round().clamp(-WMAX, WMAX) as i8)
        .collect();
    let qb: Vec<i32> = b
        .iter()
        .map(|&v| (f64::from(v) * WMAX / s).round().clamp(-lim, lim) as i32)
        .collect();
    Dense::bytes(&qw, &qb, mult, shift)
}

fn quant_latents(p: &AttnParams) -> Vec<u8> {
    p.slice(p.layout.latents)
        .iter()
        .map(|&v| ((f64::from(v) * WMAX).round().clamp(-WMAX, WMAX) as i8) as u8)
        .collect()
}

fn quant_ln(p: &AttnParams, span: LnSpan) -> Vec<u8> {
    let (gamma, beta) = p.ln(span);
    let scale = WMAX * LN_Q8 as f64;
    let lim = 1_000_000_000.0;
    let qg: Vec<i32> = gamma
        .iter()
        .map(|&v| (f64::from(v) * scale).round().clamp(-lim, lim) as i32)
        .collect();
    let qb: Vec<i32> = beta
        .iter()
        .map(|&v| (f64::from(v) * scale).round().clamp(-lim, lim) as i32)
        .collect();
    LayerNorm::bytes(&qg, &qb)
}

fn build_file(
    p: &AttnParams,
    name: &str,
    (seats, facts): (u8, bool),
    gold: Option<[u64; 2]>,
) -> Vec<u8> {
    let l = p.layout;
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
        major: MAJOR,
        front: if facts { FRONT } else { FRONT_NO_FACTS },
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
        scratch_bytes: 0,
        gold,
    };
    let payloads: [Vec<u8>; LAYER_COUNT - 1] = [
        quant_dense(p, l.obj_in, DenseKind::Requant),
        quant_latents(p),
        quant_dense(p, l.k_proj, DenseKind::Requant),
        quant_dense(p, l.v_proj, DenseKind::Requant),
        quant_dense(p, l.o_proj, DenseKind::Requant),
        quant_ln(p, l.ln_attn),
        quant_dense(p, l.ffn1, DenseKind::Requant),
        quant_dense(p, l.ffn2, DenseKind::Requant),
        quant_ln(p, l.ln_ffn),
        quant_dense(p, l.seat_enc, DenseKind::Requant),
        quant_dense(p, l.trunk1, DenseKind::Requant),
        quant_ln(p, l.ln_trunk),
        quant_dense(p, l.trunk2, DenseKind::Requant),
        quant_dense(p, l.val_head, DenseKind::Value),
        quant_dense(p, l.opt_in, DenseKind::Requant),
        quant_dense(p, l.pol1, DenseKind::Requant),
        quant_dense(p, l.pol2, DenseKind::Policy),
    ];
    write_net(&info, &l.cfg, &payloads)
}

/// Loads an exported `attn/1` `gxnet/2` file at `level`.
pub fn load(b: &[u8], level: Level) -> Result<Loaded, Error> {
    let archs = Archs::for_level(level);
    gx_infer::load(b, &Registry::builtin(), &archs)
        .map_err(|_| Error::Input("the exported attn/1 net does not load"))
}

/// Quantizes `p` (dropping the 4 `M4` aux heads), computes its `GOLD` digests
/// through `gx_infer::kit::gold`, and returns the final `gxnet/2` bytes.
/// `facts`: it was trained on card facts, so it reads them in play.
pub fn export(p: &AttnParams, name: &str, seats: u8, facts: bool) -> Result<Vec<u8>, Error> {
    finite("weights", &p.data)?;
    if !(1..=8).contains(&seats) {
        return Err(Error::Input("a value head of 1 to 8 seats"));
    }
    let raw = build_file(p, name, (seats, facts), None);
    let m = load(&raw, Level::SCALAR)?;
    let gold = gx_infer::kit::gold(m.as_ref(), &ROWS_2)
        .map_err(|_| Error::Input("the integer attn/1 net failed a fixed observation"))?;
    Ok(build_file(p, name, (seats, facts), Some(gold)))
}

fn first_max<T: PartialOrd + Copy>(x: &[T]) -> usize {
    (0..x.len()).fold(0, |b, i| if x[i] > x[b] { i } else { b })
}

/// Measures agreement between the `f32` model `p` and the loaded integer
/// `attn/1` model `m` over `xs` (both reading `rows/3` with `facts = None`
/// so quantization error is isolated from external `CardFacts`).
pub fn agreement(
    lv: Level,
    p: &AttnParams,
    m: &dyn Model,
    xs: &[Obs<'_>],
) -> Result<Agreement, Error> {
    let info = m.info();
    let (seats, pol) = (info.heads[0].len, info.offset(1));
    let mut s = Scratch::new(info);
    let mut cells = vec![0i32; info.out_cells()];
    let mut w = AttnWork::default();
    let eval_cfg = AttnTrainCfg {
        model: p.layout.cfg,
        val_drop: 0.0,
        val_smooth: 0.0,
        aux: false,
        ..AttnTrainCfg::default()
    };
    let (mut a, mut sum) = (Agreement::default(), 0.0f64);
    for x in xs {
        let input = InputV3::new(x, usize::from(seats), None)?;
        let t = AttnTarget::default();
        model::forward(lv, &eval_cfg, p, &input, &t, &mut w)?;
        finite("shares", &w.val_probs)?;
        m.eval(x, info.all(), &mut s, &mut Out { cells: &mut cells })
            .map_err(|_| Error::Input("the integer attn/1 net refused an observation"))?;
        for (&f, &v) in w.val_probs.iter().zip(&cells) {
            let d = (f64::from(f) * f64::from(POT) - f64::from(v)).abs();
            a.share_max = a.share_max.max(d);
            sum += d;
            a.shares += 1;
        }
        let n = usize::from(x.n);
        if n > 0 {
            a.decisions += 1;
            let same = first_max(&w.pol_logits[..n]) == first_max(&cells[pol..pol + n]);
            a.argmax_same += u32::from(same);
        }
        a.observations += 1;
    }
    a.share_mean = sum / f64::from(a.shares.max(1));
    Ok(a)
}
