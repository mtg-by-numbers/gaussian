//! Exact `f32` forward and backward pass of `attn/1` (`Perceiver / ISAB`)
//! plus `M4` training-only auxiliary heads and seeded `val_drop` dropout.

mod backward;
mod stages;

pub use backward::loss_grad;

use core::f64::consts::LN_2;

use gx_encode::rows::v3::GAME3_DIM;
use gx_simd::Level;

use crate::Error;
use crate::attn::AttnTrainCfg;
use crate::attn::input::{AttnTarget, InputV3};
use crate::attn::param::{AttnParams, DenseSpan, LnSpan};
use crate::layer::{Shape, dense};

/// LayerNorm epsilon in `f32` units (`x_f32 = x_i32 / 127`).
const LN_EPS: f32 = 1e-5;

/// Losses for one `attn/1` sample (unweighted main + aux losses).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttnLoss {
    pub value: f32,
    pub policy: f32,
    pub aux_place2: f32,
    pub aux_surv: f32,
    pub aux_lead4: f32,
    pub aux_opt_q: f32,
}

impl AttnLoss {
    /// Weighted total scalar loss matching `loss_grad`'s gradients.
    pub fn total(&self, c: &AttnTrainCfg) -> f32 {
        let mut s = c.val_w * self.value + c.pol_w * self.policy;
        if c.aux {
            s += c.aux_place2_w * self.aux_place2
                + c.aux_surv_w * self.aux_surv
                + c.aux_lead4_w * self.aux_lead4
                + c.aux_opt_q_w * self.aux_opt_q;
        }
        s
    }

    pub fn add_assign(&mut self, o: AttnLoss) {
        self.value += o.value;
        self.policy += o.policy;
        self.aux_place2 += o.aux_place2;
        self.aux_surv += o.aux_surv;
        self.aux_lead4 += o.aux_lead4;
        self.aux_opt_q += o.aux_opt_q;
    }
}

/// Reusable scratch buffers for `attn/1` forward and backward passes.
#[derive(Clone, Debug, Default)]
pub struct AttnWork {
    // Inputs expanded to f32
    pub game_f: [f32; GAME3_DIM],
    pub objs_f: Vec<f32>,
    pub seats_f: Vec<f32>,
    pub opts_f: Vec<f32>,
    // Perceiver / ISAB forward activations
    pub obj_emb: Vec<f32>,
    pub obj_emb_m: Vec<bool>,
    pub k_obj: Vec<f32>,
    pub k_obj_m: Vec<bool>,
    pub v_obj: Vec<f32>,
    pub v_obj_m: Vec<bool>,
    pub attn_w: Vec<f32>,
    pub attn_out: Vec<f32>,
    pub o_out: Vec<f32>,
    pub o_out_m: Vec<bool>,
    pub ln_attn_in: Vec<f32>,
    pub ln_attn_norm: Vec<f32>,
    pub ln_attn_inv_std: Vec<f32>,
    pub ln_attn_m: Vec<bool>,
    pub lat1: Vec<f32>,
    pub ffn1_h: Vec<f32>,
    pub ffn1_m: Vec<bool>,
    pub ffn2_out: Vec<f32>,
    pub ffn2_m: Vec<bool>,
    pub ln_ffn_in: Vec<f32>,
    pub ln_ffn_norm: Vec<f32>,
    pub ln_ffn_inv_std: Vec<f32>,
    pub ln_ffn_m: Vec<bool>,
    pub lat2: Vec<f32>,
    // Seat & trunk forward activations
    pub seat_emb: Vec<f32>,
    pub seat_emb_m: Vec<bool>,
    pub seat_ctx: Vec<f32>,
    pub trunk_in: Vec<f32>,
    pub t1_pre: Vec<f32>,
    pub t1_pre_m: Vec<bool>,
    pub ln_trunk_norm: Vec<f32>,
    pub ln_trunk_inv_std: Vec<f32>,
    pub ln_trunk_m: Vec<bool>,
    pub t1: Vec<f32>,
    pub t2_raw: Vec<f32>,
    pub t2_raw_m: Vec<bool>,
    pub t2: Vec<f32>,
    pub t2_res_m: Vec<bool>,
    pub t2_val: Vec<f32>,
    pub val_drop_m: Vec<bool>,
    pub val_logits: Vec<f32>,
    pub val_probs: Vec<f32>,
    pub val_target_buf: Vec<f32>,
    // Policy forward activations
    pub opt_in_buf: Vec<f32>,
    pub opt_emb: Vec<f32>,
    pub opt_emb_m: Vec<bool>,
    pub opt_mean: Vec<f32>,
    pub opt_max: Vec<f32>,
    pub opt_argmax: Vec<usize>,
    pub pol1_in: Vec<f32>,
    pub pol1_h: Vec<f32>,
    pub pol1_m: Vec<bool>,
    pub pol_logits: Vec<f32>,
    pub pol_probs: Vec<f32>,
    // Aux outputs
    pub aux_p2_logits: Vec<f32>,
    pub aux_p2_probs: Vec<f32>,
    pub aux_surv_pred: Vec<f32>,
    pub aux_lead4_pred: Vec<f32>,
    pub aux_opt_q_pred: Vec<f32>,
    // Backward scratch
    d_val_logits: Vec<f32>,
    d_t2_val: Vec<f32>,
    d_t2: Vec<f32>,
    d_t2_raw: Vec<f32>,
    d_t1: Vec<f32>,
    d_t1_pre: Vec<f32>,
    d_trunk_in: Vec<f32>,
    d_seat_emb: Vec<f32>,
    d_seat_ctx: Vec<f32>,
    d_lat2: Vec<f32>,
    d_ln_ffn_in: Vec<f32>,
    d_ffn2_out: Vec<f32>,
    d_ffn1_h: Vec<f32>,
    d_lat1: Vec<f32>,
    d_ln_attn_in: Vec<f32>,
    d_o_out: Vec<f32>,
    d_attn_out: Vec<f32>,
    d_k_obj: Vec<f32>,
    d_v_obj: Vec<f32>,
    d_obj_emb: Vec<f32>,
    d_pol_logits: Vec<f32>,
    d_pol1_h: Vec<f32>,
    d_pol1_in: Vec<f32>,
    d_opt_emb: Vec<f32>,
    d_opt_mean: Vec<f32>,
    d_opt_max: Vec<f32>,
    d_opt_in_buf: Vec<f32>,
    d_aux: Vec<f32>,
    scores_tmp: Vec<f32>,
    dscores_tmp: Vec<f32>,
}

/// Exact f32 attention score multiplier matching `softmax_q16` at `attn_shift`.
#[inline]
pub fn attn_scale(attn_shift: u8) -> f32 {
    let denom = f64::from_bits((1023 + u64::from(attn_shift)) << 52);
    ((127.0 * 127.0 * LN_2) / denom) as f32
}

#[inline]
fn clamp_u7_inplace(x: &mut [f32], mask: &mut [bool]) {
    for (v, m) in x.iter_mut().zip(mask.iter_mut()) {
        *m = *v > 0.0 && *v < 1.0;
        *v = v.clamp(0.0, 1.0);
    }
}

#[inline]
fn clamp_i8_inplace(x: &mut [f32], mask: &mut [bool]) {
    for (v, m) in x.iter_mut().zip(mask.iter_mut()) {
        *m = *v > -1.0 && *v < 1.0;
        *v = v.clamp(-1.0, 1.0);
    }
}

/// A LayerNorm's saved forward buffers: the normalised inputs, each row's
/// inverse standard deviation, the output clamp's mask and the clamped output.
struct LnBufs<'a> {
    norm: &'a mut Vec<f32>,
    inv_std: &'a mut Vec<f32>,
    mask: &'a mut Vec<bool>,
    y: &'a mut Vec<f32>,
}

fn ln_forward_rows(
    x: &[f32],
    rows: usize,
    dim: usize,
    (gamma, beta): (&[f32], &[f32]),
    out: LnBufs<'_>,
) {
    let LnBufs {
        norm: norm_out,
        inv_std: inv_std_out,
        mask: mask_out,
        y: y_out,
    } = out;
    let inv_d = 1.0 / dim as f32;
    for (r, inv_slot) in inv_std_out.iter_mut().enumerate().take(rows) {
        let base = r * dim;
        let xr = &x[base..base + dim];
        let mut sum = 0.0f32;
        for &v in xr {
            sum += v;
        }
        let mean = sum * inv_d;
        let mut var_sum = 0.0f32;
        for &v in xr {
            let d = v - mean;
            var_sum += d * d;
        }
        let inv_std = 1.0 / (var_sum * inv_d + LN_EPS).sqrt();
        *inv_slot = inv_std;
        for j in 0..dim {
            let n = (xr[j] - mean) * inv_std;
            norm_out[base + j] = n;
            let pre = n * gamma[j] + beta[j];
            mask_out[base + j] = pre > 0.0 && pre < 1.0;
            y_out[base + j] = pre.clamp(0.0, 1.0);
        }
    }
}

fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn dense_fwd(
    lv: Level,
    p: &AttnParams,
    span: DenseSpan,
    x: &[f32],
    m: usize,
    y: &mut [f32],
) -> Result<(), Error> {
    let (w, b) = p.dense(span);
    let s = Shape {
        m,
        k: span.k,
        n: span.n,
    };
    dense(lv, w, b, x, s, y)?;
    Ok(())
}

fn ln_fwd(p: &AttnParams, span: LnSpan, x: &[f32], rows: usize, out: LnBufs<'_>) {
    let n = rows * span.dim;
    out.norm.resize(n, 0.0);
    out.inv_std.resize(rows, 0.0);
    out.mask.resize(n, false);
    out.y.resize(n, 0.0);
    ln_forward_rows(x, rows, span.dim, p.ln(span), out);
}

/// Forward pass of `attn/1` (plus `M4` aux heads when `c.aux` is enabled).
pub fn forward(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    x: &InputV3,
    t: &AttnTarget<'_>,
    w: &mut AttnWork,
) -> Result<AttnLoss, Error> {
    let (n_obj, m_seats, n_opts) = (x.objs, x.seats, x.opts);
    stages::expand_inputs(x, w);
    stages::cross_attention(lv, p, n_obj, w)?;
    stages::latent_ffn(lv, p, w)?;

    // Seat encoder + trunk + value head
    let mut loss = AttnLoss::default();
    if m_seats > 0 {
        stages::seat_trunk(lv, p, m_seats, w)?;
        stages::value_dropout(c, t, m_seats * p.layout.cfg.h_trunk, w);
        loss.value = stages::value_head(lv, c, p, t, m_seats, w)?;
        if c.aux {
            stages::seat_aux(lv, p, t, m_seats, w, &mut loss)?;
        }
    } else {
        w.val_logits.clear();
        w.val_probs.clear();
    }

    // Policy head (`opt_ctx`)
    if n_opts > 0 {
        stages::option_pool(lv, p, x, w)?;
        loss.policy = stages::policy_head(lv, p, x, t, w)?;
        stages::aux_opt_q(lv, c, p, t, n_opts, w, &mut loss)?;
    } else {
        w.pol_logits.clear();
        w.pol_probs.clear();
    }

    Ok(loss)
}
