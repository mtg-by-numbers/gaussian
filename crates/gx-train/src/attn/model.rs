//! Exact `f32` forward and backward pass of `attn/1` (`Perceiver / ISAB`)
//! plus `M4` training-only auxiliary heads and seeded `val_drop` dropout.

mod backward;

pub use backward::loss_grad;

use core::f64::consts::LN_2;

use gx_encode::rows::v3::{GAME3_DIM, NO_OBJ, OBJ3_DIM, OPT3_DIM, SEAT3_DIM};
use gx_simd::Level;

use crate::Error;
use crate::attn::AttnTrainCfg;
use crate::attn::input::{AttnTarget, InputV3};
use crate::attn::param::{AttnParams, DenseSpan, LnSpan};
use crate::input::expand_u7;
use crate::layer::{Shape, dense, softmax_xent};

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

#[allow(clippy::too_many_arguments)]
fn ln_forward_rows(
    x: &[f32],
    rows: usize,
    dim: usize,
    gamma: &[f32],
    beta: &[f32],
    norm_out: &mut [f32],
    inv_std_out: &mut [f32],
    mask_out: &mut [bool],
    y_out: &mut [f32],
) {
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

#[allow(clippy::too_many_arguments)]
fn ln_fwd(
    p: &AttnParams,
    span: LnSpan,
    x: &[f32],
    rows: usize,
    norm: &mut Vec<f32>,
    inv_std: &mut Vec<f32>,
    mask: &mut Vec<bool>,
    y: &mut Vec<f32>,
) {
    let n = rows * span.dim;
    norm.resize(n, 0.0);
    inv_std.resize(rows, 0.0);
    mask.resize(n, false);
    y.resize(n, 0.0);
    let (gamma, beta) = p.ln(span);
    ln_forward_rows(x, rows, span.dim, gamma, beta, norm, inv_std, mask, y);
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
    let l = p.layout;
    let cfg = l.cfg;
    let (k, d, heads, d_head) = (cfg.k_latents, cfg.d_model, cfg.n_heads, cfg.d_head());
    let (ds, ht, do_, dp) = (cfg.d_seat, cfg.h_trunk, cfg.d_opt, cfg.d_pol);
    let n_obj = x.objs;
    let m_seats = x.seats;
    let n_opts = x.opts;

    expand_u7(&x.game, &mut w.game_f);
    w.objs_f.resize(n_obj * OBJ3_DIM, 0.0);
    expand_u7(&x.feats, &mut w.objs_f);
    w.seats_f.resize(m_seats * SEAT3_DIM, 0.0);
    expand_u7(&x.seat, &mut w.seats_f);
    w.opts_f.resize(n_opts * OPT3_DIM, 0.0);
    expand_u7(&x.opt, &mut w.opts_f);

    let q_lat = p.slice(l.latents);
    w.ln_attn_in.resize(k * d, 0.0);
    if n_obj == 0 {
        w.obj_emb.clear();
        w.ln_attn_in.copy_from_slice(q_lat);
    } else {
        let obj_len = n_obj * d;
        w.obj_emb.resize(obj_len, 0.0);
        w.obj_emb_m.resize(obj_len, false);
        dense_fwd(lv, p, l.obj_in, &w.objs_f, n_obj, &mut w.obj_emb)?;
        clamp_u7_inplace(&mut w.obj_emb, &mut w.obj_emb_m);

        w.k_obj.resize(obj_len, 0.0);
        w.k_obj_m.resize(obj_len, false);
        dense_fwd(lv, p, l.k_proj, &w.obj_emb, n_obj, &mut w.k_obj)?;
        clamp_i8_inplace(&mut w.k_obj, &mut w.k_obj_m);

        w.v_obj.resize(obj_len, 0.0);
        w.v_obj_m.resize(obj_len, false);
        dense_fwd(lv, p, l.v_proj, &w.obj_emb, n_obj, &mut w.v_obj)?;
        clamp_u7_inplace(&mut w.v_obj, &mut w.v_obj_m);

        let scale = attn_scale(cfg.attn_shift);
        w.attn_w.resize(heads * k * n_obj, 0.0);
        w.attn_out.resize(k * d, 0.0);
        w.scores_tmp.resize(n_obj, 0.0);

        for h in 0..heads {
            let off = h * d_head;
            for ki in 0..k {
                let q_row = &q_lat[ki * d + off..ki * d + off + d_head];
                let mut max_s = f32::NEG_INFINITY;
                for n in 0..n_obj {
                    let k_row = &w.k_obj[n * d + off..n * d + off + d_head];
                    let mut dot = 0.0f32;
                    for j in 0..d_head {
                        dot += q_row[j] * k_row[j];
                    }
                    let s = dot * scale;
                    w.scores_tmp[n] = s;
                    if s > max_s {
                        max_s = s;
                    }
                }
                let w_off = (h * k + ki) * n_obj;
                let w_slice = &mut w.attn_w[w_off..w_off + n_obj];
                let mut sum_e = 0.0f32;
                for (ws, &sc) in w_slice.iter_mut().zip(&w.scores_tmp[..n_obj]) {
                    let e = (sc - max_s).exp();
                    *ws = e;
                    sum_e += e;
                }
                let inv_e = 1.0 / sum_e;
                for v in w_slice.iter_mut() {
                    *v *= inv_e;
                }
                for j in 0..d_head {
                    let col = off + j;
                    let mut acc = 0.0f32;
                    for (n, &wn) in w_slice.iter().enumerate() {
                        acc += wn * w.v_obj[n * d + col];
                    }
                    w.attn_out[ki * d + col] = acc;
                }
            }
        }

        w.o_out.resize(k * d, 0.0);
        w.o_out_m.resize(k * d, false);
        dense_fwd(lv, p, l.o_proj, &w.attn_out, k, &mut w.o_out)?;
        clamp_i8_inplace(&mut w.o_out, &mut w.o_out_m);

        for ((dst, &qv), &ov) in w.ln_attn_in.iter_mut().zip(q_lat).zip(&w.o_out) {
            *dst = qv + ov;
        }
    }

    ln_fwd(
        p,
        l.ln_attn,
        &w.ln_attn_in,
        k,
        &mut w.ln_attn_norm,
        &mut w.ln_attn_inv_std,
        &mut w.ln_attn_m,
        &mut w.lat1,
    );

    // Latent FFN
    w.ffn1_h.resize(k * 2 * d, 0.0);
    w.ffn1_m.resize(k * 2 * d, false);
    dense_fwd(lv, p, l.ffn1, &w.lat1, k, &mut w.ffn1_h)?;
    clamp_u7_inplace(&mut w.ffn1_h, &mut w.ffn1_m);

    w.ffn2_out.resize(k * d, 0.0);
    w.ffn2_m.resize(k * d, false);
    dense_fwd(lv, p, l.ffn2, &w.ffn1_h, k, &mut w.ffn2_out)?;
    clamp_i8_inplace(&mut w.ffn2_out, &mut w.ffn2_m);

    w.ln_ffn_in.resize(k * d, 0.0);
    for i in 0..k * d {
        w.ln_ffn_in[i] = w.lat1[i] + w.ffn2_out[i];
    }
    ln_fwd(
        p,
        l.ln_ffn,
        &w.ln_ffn_in,
        k,
        &mut w.ln_ffn_norm,
        &mut w.ln_ffn_inv_std,
        &mut w.ln_ffn_m,
        &mut w.lat2,
    );

    // Seat encoder + trunk + value head
    let mut loss = AttnLoss::default();
    let tin = cfg.trunk_in();
    let lat_len = k * d;
    if m_seats > 0 {
        w.seat_emb.resize(m_seats * ds, 0.0);
        w.seat_emb_m.resize(m_seats * ds, false);
        dense_fwd(lv, p, l.seat_enc, &w.seats_f, m_seats, &mut w.seat_emb)?;
        clamp_u7_inplace(&mut w.seat_emb, &mut w.seat_emb_m);

        w.seat_ctx.resize(ds, 0.0);
        w.seat_ctx.fill(0.0);
        let inv_m = 1.0 / m_seats as f32;
        for r in 0..m_seats {
            let row = &w.seat_emb[r * ds..(r + 1) * ds];
            for (dst, &val) in w.seat_ctx.iter_mut().zip(row) {
                *dst += val;
            }
        }
        for v in &mut w.seat_ctx {
            *v *= inv_m;
        }

        w.trunk_in.resize(m_seats * tin, 0.0);
        for r in 0..m_seats {
            let dst = &mut w.trunk_in[r * tin..(r + 1) * tin];
            dst[..GAME3_DIM].copy_from_slice(&w.game_f);
            dst[GAME3_DIM..GAME3_DIM + ds].copy_from_slice(&w.seat_emb[r * ds..(r + 1) * ds]);
            dst[GAME3_DIM + ds..GAME3_DIM + 2 * ds].copy_from_slice(&w.seat_ctx);
            dst[GAME3_DIM + 2 * ds..].copy_from_slice(&w.lat2[..lat_len]);
        }

        w.t1_pre.resize(m_seats * ht, 0.0);
        w.t1_pre_m.resize(m_seats * ht, false);
        dense_fwd(lv, p, l.trunk1, &w.trunk_in, m_seats, &mut w.t1_pre)?;
        clamp_u7_inplace(&mut w.t1_pre, &mut w.t1_pre_m);

        ln_fwd(
            p,
            l.ln_trunk,
            &w.t1_pre,
            m_seats,
            &mut w.ln_trunk_norm,
            &mut w.ln_trunk_inv_std,
            &mut w.ln_trunk_m,
            &mut w.t1,
        );

        w.t2_raw.resize(m_seats * ht, 0.0);
        w.t2_raw_m.resize(m_seats * ht, false);
        dense_fwd(lv, p, l.trunk2, &w.t1, m_seats, &mut w.t2_raw)?;
        clamp_u7_inplace(&mut w.t2_raw, &mut w.t2_raw_m);

        w.t2.resize(m_seats * ht, 0.0);
        w.t2_res_m.resize(m_seats * ht, false);
        for i in 0..m_seats * ht {
            let s = w.t1[i] + w.t2_raw[i];
            w.t2_res_m[i] = s < 1.0;
            w.t2[i] = s.min(1.0);
        }

        // Seeded inverted dropout on value trunk `t2` during training
        w.t2_val.resize(m_seats * ht, 0.0);
        w.val_drop_m.resize(m_seats * ht, true);
        if let Some(mut seed) = t.drop_seed
            && c.val_drop > 0.0
        {
            let keep = (1.0 - c.val_drop).clamp(1e-4, 1.0);
            let inv_keep = 1.0 / keep;
            for i in 0..m_seats * ht {
                let u = (splitmix(&mut seed) >> 40) as f32 * (1.0 / 16_777_216.0);
                if u < keep {
                    w.val_drop_m[i] = true;
                    w.t2_val[i] = w.t2[i] * inv_keep;
                } else {
                    w.val_drop_m[i] = false;
                    w.t2_val[i] = 0.0;
                }
            }
        } else {
            w.val_drop_m.fill(true);
            w.t2_val.copy_from_slice(&w.t2);
        }

        w.val_logits.resize(m_seats, 0.0);
        w.val_probs.resize(m_seats, 0.0);
        w.d_val_logits.resize(m_seats, 0.0);
        dense_fwd(lv, p, l.val_head, &w.t2_val, m_seats, &mut w.val_logits)?;
        if t.value.len() == m_seats {
            w.val_target_buf.resize(m_seats, 0.0);
            if t.drop_seed.is_some() && c.val_smooth > 0.0 {
                let eps = c.val_smooth;
                let uni = eps / m_seats as f32;
                for r in 0..m_seats {
                    w.val_target_buf[r] = (1.0 - eps) * t.value[r] + uni;
                }
            } else {
                w.val_target_buf.copy_from_slice(t.value);
            }
            loss.value = softmax_xent(
                lv,
                &w.val_logits,
                &w.val_target_buf,
                &mut w.val_probs,
                &mut w.d_val_logits,
            )?;
        } else {
            // Still compute probabilities for evaluation
            w.val_target_buf.resize(m_seats, 0.0);
            w.val_target_buf.fill(0.0);
            let _ = softmax_xent(
                lv,
                &w.val_logits,
                &w.val_target_buf,
                &mut w.val_probs,
                &mut w.d_val_logits,
            )?;
        }

        // Seat-level M4 aux heads
        if c.aux {
            if t.place2.len() == m_seats {
                w.aux_p2_logits.resize(m_seats, 0.0);
                w.aux_p2_probs.resize(m_seats, 0.0);
                w.d_aux.resize(m_seats, 0.0);
                dense_fwd(lv, p, l.aux_place2, &w.t2, m_seats, &mut w.aux_p2_logits)?;
                loss.aux_place2 = softmax_xent(
                    lv,
                    &w.aux_p2_logits,
                    t.place2,
                    &mut w.aux_p2_probs,
                    &mut w.d_aux,
                )?;
            }
            if t.surv.len() == m_seats {
                w.aux_surv_pred.resize(m_seats, 0.0);
                dense_fwd(lv, p, l.aux_surv, &w.t2, m_seats, &mut w.aux_surv_pred)?;
                let mut mse = 0.0f32;
                for r in 0..m_seats {
                    let diff = w.aux_surv_pred[r] - t.surv[r];
                    mse += diff * diff;
                }
                loss.aux_surv = mse / m_seats as f32;
            }
            if t.lead4.len() == m_seats {
                w.aux_lead4_pred.resize(m_seats, 0.0);
                dense_fwd(lv, p, l.aux_lead4, &w.t2, m_seats, &mut w.aux_lead4_pred)?;
                let mut mse = 0.0f32;
                for r in 0..m_seats {
                    let diff = w.aux_lead4_pred[r] - t.lead4[r];
                    mse += diff * diff;
                }
                loss.aux_lead4 = mse / m_seats as f32;
            }
        }
    } else {
        w.val_logits.clear();
        w.val_probs.clear();
    }

    // Policy head (`opt_ctx`)
    if n_opts > 0 {
        let opt_in_w = cfg.opt_in();
        let pol1_in_w = cfg.pol1_in();
        w.opt_in_buf.resize(n_opts * opt_in_w, 0.0);
        for j in 0..n_opts {
            let dst = &mut w.opt_in_buf[j * opt_in_w..(j + 1) * opt_in_w];
            dst[..OPT3_DIM].copy_from_slice(&w.opts_f[j * OPT3_DIM..(j + 1) * OPT3_DIM]);
            for (slot, &oi) in x.refs[j].iter().enumerate() {
                let slice = &mut dst[OPT3_DIM + slot * d..OPT3_DIM + (slot + 1) * d];
                if oi != NO_OBJ && usize::from(oi) < n_obj {
                    let idx = usize::from(oi);
                    slice.copy_from_slice(&w.obj_emb[idx * d..(idx + 1) * d]);
                } else {
                    slice.fill(0.0);
                }
            }
        }

        w.opt_emb.resize(n_opts * do_, 0.0);
        w.opt_emb_m.resize(n_opts * do_, false);
        dense_fwd(lv, p, l.opt_in, &w.opt_in_buf, n_opts, &mut w.opt_emb)?;
        clamp_u7_inplace(&mut w.opt_emb, &mut w.opt_emb_m);

        w.opt_mean.resize(do_, 0.0);
        w.opt_mean.fill(0.0);
        w.opt_max.resize(do_, f32::NEG_INFINITY);
        w.opt_max.fill(f32::NEG_INFINITY);
        w.opt_argmax.resize(do_, 0);
        for j in 0..n_opts {
            let row = &w.opt_emb[j * do_..(j + 1) * do_];
            for (col, &v) in row.iter().enumerate() {
                w.opt_mean[col] += v;
                if v > w.opt_max[col] {
                    w.opt_max[col] = v;
                    w.opt_argmax[col] = j;
                }
            }
        }
        let inv_opts = 1.0 / n_opts as f32;
        for v in &mut w.opt_mean {
            *v *= inv_opts;
        }

        let viewer = x.viewer_row();
        w.pol1_in.resize(n_opts * pol1_in_w, 0.0);
        for j in 0..n_opts {
            let dst = &mut w.pol1_in[j * pol1_in_w..(j + 1) * pol1_in_w];
            dst[..do_].copy_from_slice(&w.opt_emb[j * do_..(j + 1) * do_]);
            if let Some(vr) = viewer {
                dst[do_..do_ + ht].copy_from_slice(&w.t2[vr * ht..(vr + 1) * ht]);
            } else {
                dst[do_..do_ + ht].fill(0.0);
            }
            dst[do_ + ht..2 * do_ + ht].copy_from_slice(&w.opt_mean);
            dst[2 * do_ + ht..3 * do_ + ht].copy_from_slice(&w.opt_max);
        }

        w.pol1_h.resize(n_opts * dp, 0.0);
        w.pol1_m.resize(n_opts * dp, false);
        dense_fwd(lv, p, l.pol1, &w.pol1_in, n_opts, &mut w.pol1_h)?;
        clamp_u7_inplace(&mut w.pol1_h, &mut w.pol1_m);

        w.pol_logits.resize(n_opts, 0.0);
        w.pol_probs.resize(n_opts, 0.0);
        w.d_pol_logits.resize(n_opts, 0.0);
        dense_fwd(lv, p, l.pol2, &w.pol1_h, n_opts, &mut w.pol_logits)?;

        if t.policy.len() == n_opts {
            loss.policy = softmax_xent(
                lv,
                &w.pol_logits,
                t.policy,
                &mut w.pol_probs,
                &mut w.d_pol_logits,
            )?;
        } else {
            w.d_aux.resize(n_opts, 0.0);
            w.d_aux.fill(0.0);
            let _ = softmax_xent(
                lv,
                &w.pol_logits,
                &w.d_aux,
                &mut w.pol_probs,
                &mut w.d_pol_logits,
            )?;
        }

        if c.aux && t.opt_q.len() == n_opts && t.opt_q_mask.len() == n_opts {
            let cnt = t.opt_q_mask.iter().filter(|&&b| b).count();
            if cnt > 0 {
                w.aux_opt_q_pred.resize(n_opts, 0.0);
                dense_fwd(lv, p, l.aux_opt_q, &w.pol1_h, n_opts, &mut w.aux_opt_q_pred)?;
                let mut mse = 0.0f32;
                for j in 0..n_opts {
                    if t.opt_q_mask[j] {
                        let diff = w.aux_opt_q_pred[j] - t.opt_q[j];
                        mse += diff * diff;
                    }
                }
                loss.aux_opt_q = mse / cnt as f32;
            }
        }
    } else {
        w.pol_logits.clear();
        w.pol_probs.clear();
    }

    Ok(loss)
}
