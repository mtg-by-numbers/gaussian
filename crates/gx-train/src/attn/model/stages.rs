//! Forward stages of `attn/1`: input expansion, the object cross-attention
//! block, the latent FFN, the seat encoder and trunk, and the value, policy and
//! `M4` aux heads. `forward` runs them in order.

use gx_encode::rows::v3::{GAME3_DIM, NO_OBJ, OBJ3_DIM, OPT3_DIM, SEAT3_DIM};
use gx_simd::Level;
use gx_simd::f32 as k;

use super::{
    AttnLoss, AttnWork, LnBufs, attn_scale, clamp_i8_inplace, clamp_u7_inplace, dense_fwd, ln_fwd,
    splitmix,
};
use crate::Error;
use crate::attn::AttnTrainCfg;
use crate::attn::input::{AttnTarget, InputV3};
use crate::attn::param::AttnParams;
use crate::input::expand_u7;
use crate::layer::{softmax_value_loss, softmax_xent, softmax_xent_masked};

/// Expands the u7 game, object, seat and option rows of `x` to `f32`.
pub(super) fn expand_inputs(x: &InputV3, w: &mut AttnWork) {
    expand_u7(&x.game, &mut w.game_f);
    w.objs_f.resize(x.objs * OBJ3_DIM, 0.0);
    expand_u7(&x.feats, &mut w.objs_f);
    w.seats_f.resize(x.seats * SEAT3_DIM, 0.0);
    expand_u7(&x.seat, &mut w.seats_f);
    w.opts_f.resize(x.opts * OPT3_DIM, 0.0);
    expand_u7(&x.opt, &mut w.opts_f);
}

/// The object cross-attention block: the latents attend over the object
/// embeddings, `o_proj`, the `+ Q` residual, then the post-attention LayerNorm
/// into `lat1`.
pub(super) fn cross_attention(
    lv: Level,
    p: &AttnParams,
    n_obj: usize,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let (k, d) = (l.cfg.k_latents, l.cfg.d_model);
    let q_lat = p.slice(l.latents);
    w.ln_attn_in.resize(k * d, 0.0);
    if n_obj == 0 {
        w.obj_emb.clear();
        w.ln_attn_in.copy_from_slice(q_lat);
    } else {
        object_projections(lv, p, n_obj, w)?;
        attention_heads(p, n_obj, w);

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
        LnBufs {
            norm: &mut w.ln_attn_norm,
            inv_std: &mut w.ln_attn_inv_std,
            mask: &mut w.ln_attn_m,
            y: &mut w.lat1,
        },
    );
    Ok(())
}

/// The clamped object embeddings and their key and value projections.
fn object_projections(
    lv: Level,
    p: &AttnParams,
    n_obj: usize,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let obj_len = n_obj * l.cfg.d_model;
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
    Ok(())
}

/// Each head's softmax attention of every latent over the objects: weights
/// into `attn_w`, the weighted values into `attn_out`.
fn attention_heads(p: &AttnParams, n_obj: usize, w: &mut AttnWork) {
    let cfg = p.layout.cfg;
    let (k, d, heads, d_head) = (cfg.k_latents, cfg.d_model, cfg.n_heads, cfg.d_head());
    let q_lat = p.slice(p.layout.latents);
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
}

/// The latent FFN (`ffn1`, `ffn2`, the residual) and its LayerNorm into `lat2`.
pub(super) fn latent_ffn(lv: Level, p: &AttnParams, w: &mut AttnWork) -> Result<(), Error> {
    let l = p.layout;
    let (k, d) = (l.cfg.k_latents, l.cfg.d_model);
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
        LnBufs {
            norm: &mut w.ln_ffn_norm,
            inv_std: &mut w.ln_ffn_inv_std,
            mask: &mut w.ln_ffn_m,
            y: &mut w.lat2,
        },
    );
    Ok(())
}

/// The seat encoder, the mean seat context, the trunk input rows, `trunk1`,
/// its LayerNorm, `trunk2` and the clamped residual into `t2`.
pub(super) fn seat_trunk(
    lv: Level,
    p: &AttnParams,
    m_seats: usize,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let cfg = l.cfg;
    let (ds, ht) = (cfg.d_seat, cfg.h_trunk);
    let tin = cfg.trunk_in();
    let lat_len = cfg.k_latents * cfg.d_model;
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
        LnBufs {
            norm: &mut w.ln_trunk_norm,
            inv_std: &mut w.ln_trunk_inv_std,
            mask: &mut w.ln_trunk_m,
            y: &mut w.t1,
        },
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
    Ok(())
}

/// Seeded inverted dropout of the `n` values of `t2` into `t2_val` during
/// training; a copy without a seed or a rate.
pub(super) fn value_dropout(c: &AttnTrainCfg, t: &AttnTarget<'_>, n: usize, w: &mut AttnWork) {
    w.t2_val.resize(n, 0.0);
    w.val_drop_m.resize(n, true);
    if let Some(mut seed) = t.drop_seed
        && c.val_drop > 0.0
    {
        let keep = (1.0 - c.val_drop).clamp(1e-4, 1.0);
        let inv_keep = 1.0 / keep;
        for i in 0..n {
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
}

/// The value head: logits, probabilities and, with a target, the (smoothed)
/// target's cross-entropy (`0.0` without one).
pub(super) fn value_head(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    t: &AttnTarget<'_>,
    m_seats: usize,
    w: &mut AttnWork,
) -> Result<f32, Error> {
    w.val_logits.resize(m_seats, 0.0);
    w.val_probs.resize(m_seats, 0.0);
    w.d_val_logits.resize(m_seats, 0.0);
    dense_fwd(
        lv,
        p,
        p.layout.val_head,
        &w.t2_val,
        m_seats,
        &mut w.val_logits,
    )?;
    if t.value.len() == m_seats {
        w.val_target_buf.resize(m_seats, 0.0);
        let t_sum = k::sum(lv, t.value);
        if t.drop_seed.is_some() && c.val_smooth > 0.0 && t_sum > 0.0 {
            let eps = c.val_smooth;
            let scale = if t_sum >= 1.0 - 1e-4 { 1.0 } else { t_sum };
            let uni = (eps * scale) / m_seats as f32;
            for r in 0..m_seats {
                w.val_target_buf[r] = (1.0 - eps) * t.value[r] + uni;
            }
        } else {
            w.val_target_buf.copy_from_slice(t.value);
        }
        Ok(softmax_value_loss(
            lv,
            &w.val_logits,
            &w.val_target_buf,
            &mut w.val_probs,
            &mut w.d_val_logits,
        )?)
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
        Ok(0.0)
    }
}

/// The mean squared error of the first `n` predictions against `target`.
fn mean_sq_err(pred: &[f32], target: &[f32], n: usize) -> f32 {
    let mut mse = 0.0f32;
    for r in 0..n {
        let diff = pred[r] - target[r];
        mse += diff * diff;
    }
    mse / n as f32
}

/// The seat-level `M4` aux heads (`place2`, `surv`, `lead4`) over `t2` and
/// their losses, each only where its target has a row per seat.
pub(super) fn seat_aux(
    lv: Level,
    p: &AttnParams,
    t: &AttnTarget<'_>,
    m_seats: usize,
    w: &mut AttnWork,
    loss: &mut AttnLoss,
) -> Result<(), Error> {
    let l = p.layout;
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
        loss.aux_surv = mean_sq_err(&w.aux_surv_pred, t.surv, m_seats);
    }
    if t.lead4.len() == m_seats {
        w.aux_lead4_pred.resize(m_seats, 0.0);
        dense_fwd(lv, p, l.aux_lead4, &w.t2, m_seats, &mut w.aux_lead4_pred)?;
        loss.aux_lead4 = mean_sq_err(&w.aux_lead4_pred, t.lead4, m_seats);
    }
    Ok(())
}

/// The option rows (`opt3` features, then each referenced object's
/// embedding), `opt_in`, and the mean and max pools over the options.
pub(super) fn option_pool(
    lv: Level,
    p: &AttnParams,
    x: &InputV3,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let (d, do_) = (l.cfg.d_model, l.cfg.d_opt);
    let (n_obj, n_opts) = (x.objs, x.opts);
    let opt_in_w = l.cfg.opt_in();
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
    Ok(())
}

/// The policy head (`opt_ctx`): `pol1` input rows (option, viewer trunk,
/// pools), `pol1`, `pol2`, probabilities and, with a target, its
/// cross-entropy (`0.0` without one).
pub(super) fn policy_head(
    lv: Level,
    p: &AttnParams,
    x: &InputV3,
    t: &AttnTarget<'_>,
    w: &mut AttnWork,
) -> Result<f32, Error> {
    let l = p.layout;
    let (ht, do_, dp) = (l.cfg.h_trunk, l.cfg.d_opt, l.cfg.d_pol);
    let n_opts = x.opts;
    let pol1_in_w = l.cfg.pol1_in();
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
        if !t.policy_mask.is_empty() && t.policy_mask.len() != n_opts {
            return Err(Error::Input(
                "a policy mask of another length than its head",
            ));
        }
        Ok(softmax_xent_masked(
            lv,
            &w.pol_logits,
            t.policy,
            t.policy_mask,
            &mut w.pol_probs,
            &mut w.d_pol_logits,
        )?)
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
        Ok(0.0)
    }
}

/// The `M4` option-value aux head over `pol1_h`: its masked mean squared
/// error into `loss.aux_opt_q` when aux is on and some option has a target.
pub(super) fn aux_opt_q(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    t: &AttnTarget<'_>,
    n_opts: usize,
    w: &mut AttnWork,
    loss: &mut AttnLoss,
) -> Result<(), Error> {
    if c.aux && t.opt_q.len() == n_opts && t.opt_q_mask.len() == n_opts {
        let cnt = t.opt_q_mask.iter().filter(|&&b| b).count();
        if cnt > 0 {
            w.aux_opt_q_pred.resize(n_opts, 0.0);
            dense_fwd(
                lv,
                p,
                p.layout.aux_opt_q,
                &w.pol1_h,
                n_opts,
                &mut w.aux_opt_q_pred,
            )?;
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
    Ok(())
}
