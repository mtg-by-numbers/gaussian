//! Backward pass (`loss_grad`) for `attn/1` + `M4` auxiliary heads.

use gx_encode::rows::v3::{GAME3_DIM, NO_OBJ, OPT3_DIM};
use gx_simd::Level;

use crate::Error;
use crate::attn::AttnTrainCfg;
use crate::attn::input::{AttnTarget, InputV3};
use crate::attn::model::{AttnLoss, AttnWork, attn_scale, forward};
use crate::attn::param::{AttnParams, DenseSpan, LnSpan};
use crate::layer::{Shape, dense_back, softmax_xent};

#[inline]
fn gate_inplace(dx: &mut [f32], mask: &[bool]) {
    for (d, &m) in dx.iter_mut().zip(mask) {
        if !m {
            *d = 0.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ln_backward_rows(
    dy: &[f32],
    rows: usize,
    dim: usize,
    gamma: &[f32],
    norm: &[f32],
    inv_std: &[f32],
    mask: &[bool],
    dgamma: &mut [f32],
    dbeta: &mut [f32],
    dx: &mut [f32],
) {
    let inv_d = 1.0 / dim as f32;
    for (r, &istd) in inv_std.iter().enumerate().take(rows) {
        let base = r * dim;
        let mut sum_dn = 0.0f32;
        let mut sum_dn_n = 0.0f32;
        for j in 0..dim {
            let idx = base + j;
            if mask[idx] {
                let dp = dy[idx];
                let n = norm[idx];
                dgamma[j] += dp * n;
                dbeta[j] += dp;
                let dn = dp * gamma[j];
                sum_dn += dn;
                sum_dn_n += dn * n;
            }
        }
        let mean_dn = sum_dn * inv_d;
        let mean_dn_n = sum_dn_n * inv_d;
        for (j, &g_val) in gamma.iter().enumerate().take(dim) {
            let idx = base + j;
            let dn = if mask[idx] { dy[idx] * g_val } else { 0.0 };
            dx[idx] += istd * (dn - mean_dn - norm[idx] * mean_dn_n);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dense_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    span: DenseSpan,
    x: &[f32],
    dy: &[f32],
    m: usize,
    dx: Option<&mut [f32]>,
) -> Result<(), Error> {
    let (w, _) = p.dense(span);
    let (dw, db) = g.dense_mut(span);
    let s = Shape {
        m,
        k: span.k,
        n: span.n,
    };
    dense_back(lv, w, x, dy, s, (dw, db), dx)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn ln_bwd(
    p: &AttnParams,
    g: &mut AttnParams,
    span: LnSpan,
    dy: &[f32],
    rows: usize,
    norm: &[f32],
    inv_std: &[f32],
    mask: &[bool],
    dx: &mut [f32],
) {
    let (gamma, _) = p.ln(span);
    let (dg, db) = g.ln_mut(span);
    ln_backward_rows(dy, rows, span.dim, gamma, norm, inv_std, mask, dg, db, dx);
}

/// Forward + backward pass: accumulates gradients of `loss.total(c)` into `g`.
pub fn loss_grad(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    x: &InputV3,
    t: &AttnTarget<'_>,
    w: &mut AttnWork,
    g: &mut AttnParams,
) -> Result<AttnLoss, Error> {
    let loss = forward(lv, c, p, x, t, w)?;
    let l = p.layout;
    let cfg = l.cfg;
    let (k, d, heads, d_head) = (cfg.k_latents, cfg.d_model, cfg.n_heads, cfg.d_head());
    let (ds, ht, do_, dp) = (cfg.d_seat, cfg.h_trunk, cfg.d_opt, cfg.d_pol);
    let n_obj = x.objs;
    let m_seats = x.seats;
    let n_opts = x.opts;

    w.d_t2.resize(m_seats * ht, 0.0);
    w.d_t2.fill(0.0);
    w.d_obj_emb.resize(n_obj * d, 0.0);
    w.d_obj_emb.fill(0.0);

    // 1. Policy head + aux_opt_q backward
    if n_opts > 0 {
        let has_pol = t.policy.len() == n_opts && c.pol_w != 0.0;
        let q_cnt = if c.aux
            && c.aux_opt_q_w != 0.0
            && t.opt_q.len() == n_opts
            && t.opt_q_mask.len() == n_opts
        {
            t.opt_q_mask.iter().filter(|&&b| b).count()
        } else {
            0
        };
        if has_pol || q_cnt > 0 {
            w.d_pol1_h.resize(n_opts * dp, 0.0);
            w.d_pol1_h.fill(0.0);

            if has_pol {
                for v in &mut w.d_pol_logits {
                    *v *= c.pol_w;
                }
                dense_bwd(
                    lv,
                    p,
                    g,
                    l.pol2,
                    &w.pol1_h,
                    &w.d_pol_logits,
                    n_opts,
                    Some(&mut w.d_pol1_h),
                )?;
            }
            if q_cnt > 0 {
                w.d_aux.resize(n_opts, 0.0);
                let scale = 2.0 * c.aux_opt_q_w / q_cnt as f32;
                for j in 0..n_opts {
                    w.d_aux[j] = if t.opt_q_mask[j] {
                        scale * (w.aux_opt_q_pred[j] - t.opt_q[j])
                    } else {
                        0.0
                    };
                }
                dense_bwd(
                    lv,
                    p,
                    g,
                    l.aux_opt_q,
                    &w.pol1_h,
                    &w.d_aux,
                    n_opts,
                    Some(&mut w.d_pol1_h),
                )?;
            }

            gate_inplace(&mut w.d_pol1_h, &w.pol1_m);
            let pol1_in_w = cfg.pol1_in();
            w.d_pol1_in.resize(n_opts * pol1_in_w, 0.0);
            w.d_pol1_in.fill(0.0);
            dense_bwd(
                lv,
                p,
                g,
                l.pol1,
                &w.pol1_in,
                &w.d_pol1_h,
                n_opts,
                Some(&mut w.d_pol1_in),
            )?;

            w.d_opt_emb.resize(n_opts * do_, 0.0);
            w.d_opt_emb.fill(0.0);
            w.d_opt_mean.resize(do_, 0.0);
            w.d_opt_mean.fill(0.0);
            w.d_opt_max.resize(do_, 0.0);
            w.d_opt_max.fill(0.0);
            let viewer = x.viewer_row();

            for j in 0..n_opts {
                let src = &w.d_pol1_in[j * pol1_in_w..(j + 1) * pol1_in_w];
                let oe = &mut w.d_opt_emb[j * do_..(j + 1) * do_];
                for col in 0..do_ {
                    oe[col] += src[col];
                }
                if let Some(vr) = viewer {
                    let dt = &mut w.d_t2[vr * ht..(vr + 1) * ht];
                    for col in 0..ht {
                        dt[col] += src[do_ + col];
                    }
                }
                for col in 0..do_ {
                    w.d_opt_mean[col] += src[do_ + ht + col];
                    w.d_opt_max[col] += src[2 * do_ + ht + col];
                }
            }
            let inv_opts = 1.0 / n_opts as f32;
            for j in 0..n_opts {
                let oe = &mut w.d_opt_emb[j * do_..(j + 1) * do_];
                for (dst, &dm) in oe.iter_mut().zip(&w.d_opt_mean) {
                    *dst += dm * inv_opts;
                }
            }
            for col in 0..do_ {
                let best = w.opt_argmax[col];
                w.d_opt_emb[best * do_ + col] += w.d_opt_max[col];
            }

            gate_inplace(&mut w.d_opt_emb, &w.opt_emb_m);
            let opt_in_w = cfg.opt_in();
            w.d_opt_in_buf.resize(n_opts * opt_in_w, 0.0);
            w.d_opt_in_buf.fill(0.0);
            dense_bwd(
                lv,
                p,
                g,
                l.opt_in,
                &w.opt_in_buf,
                &w.d_opt_emb,
                n_opts,
                Some(&mut w.d_opt_in_buf),
            )?;

            for j in 0..n_opts {
                let src = &w.d_opt_in_buf[j * opt_in_w..(j + 1) * opt_in_w];
                for (slot, &oi) in x.refs[j].iter().enumerate() {
                    if oi != NO_OBJ && usize::from(oi) < n_obj {
                        let idx = usize::from(oi);
                        let dst = &mut w.d_obj_emb[idx * d..(idx + 1) * d];
                        let s_off = OPT3_DIM + slot * d;
                        for col in 0..d {
                            dst[col] += src[s_off + col];
                        }
                    }
                }
            }
        }
    }

    // 2. Value head + seat aux heads + trunk backward
    w.d_lat2.resize(k * d, 0.0);
    w.d_lat2.fill(0.0);
    if m_seats > 0 {
        if t.value.len() == m_seats && c.val_w != 0.0 {
            for v in &mut w.d_val_logits {
                *v *= c.val_w;
            }
            w.d_t2_val.resize(m_seats * ht, 0.0);
            w.d_t2_val.fill(0.0);
            dense_bwd(
                lv,
                p,
                g,
                l.val_head,
                &w.t2_val,
                &w.d_val_logits,
                m_seats,
                Some(&mut w.d_t2_val),
            )?;
            if t.drop_seed.is_some() && c.val_drop > 0.0 {
                let inv_keep = 1.0 / (1.0 - c.val_drop).clamp(1e-4, 1.0);
                for i in 0..m_seats * ht {
                    if w.val_drop_m[i] {
                        w.d_t2[i] += w.d_t2_val[i] * inv_keep;
                    }
                }
            } else {
                for i in 0..m_seats * ht {
                    w.d_t2[i] += w.d_t2_val[i];
                }
            }
        }

        if c.aux {
            if t.place2.len() == m_seats && c.aux_place2_w != 0.0 {
                w.d_aux.resize(m_seats, 0.0);
                let _ = softmax_xent(
                    lv,
                    &w.aux_p2_logits,
                    t.place2,
                    &mut w.aux_p2_probs,
                    &mut w.d_aux,
                )?;
                for v in &mut w.d_aux {
                    *v *= c.aux_place2_w;
                }
                dense_bwd(
                    lv,
                    p,
                    g,
                    l.aux_place2,
                    &w.t2,
                    &w.d_aux,
                    m_seats,
                    Some(&mut w.d_t2),
                )?;
            }
            if t.surv.len() == m_seats && c.aux_surv_w != 0.0 {
                w.d_aux.resize(m_seats, 0.0);
                let scale = 2.0 * c.aux_surv_w / m_seats as f32;
                for r in 0..m_seats {
                    w.d_aux[r] = scale * (w.aux_surv_pred[r] - t.surv[r]);
                }
                dense_bwd(
                    lv,
                    p,
                    g,
                    l.aux_surv,
                    &w.t2,
                    &w.d_aux,
                    m_seats,
                    Some(&mut w.d_t2),
                )?;
            }
            if t.lead4.len() == m_seats && c.aux_lead4_w != 0.0 {
                w.d_aux.resize(m_seats, 0.0);
                let scale = 2.0 * c.aux_lead4_w / m_seats as f32;
                for r in 0..m_seats {
                    w.d_aux[r] = scale * (w.aux_lead4_pred[r] - t.lead4[r]);
                }
                dense_bwd(
                    lv,
                    p,
                    g,
                    l.aux_lead4,
                    &w.t2,
                    &w.d_aux,
                    m_seats,
                    Some(&mut w.d_t2),
                )?;
            }
        }

        // Residual `t2 = min(1, t1 + t2_raw)`
        w.d_t1.resize(m_seats * ht, 0.0);
        w.d_t2_raw.resize(m_seats * ht, 0.0);
        for i in 0..m_seats * ht {
            let d_sum = if w.t2_res_m[i] { w.d_t2[i] } else { 0.0 };
            w.d_t1[i] = d_sum;
            w.d_t2_raw[i] = if w.t2_raw_m[i] { d_sum } else { 0.0 };
        }
        dense_bwd(
            lv,
            p,
            g,
            l.trunk2,
            &w.t1,
            &w.d_t2_raw,
            m_seats,
            Some(&mut w.d_t1),
        )?;

        w.d_t1_pre.resize(m_seats * ht, 0.0);
        w.d_t1_pre.fill(0.0);
        ln_bwd(
            p,
            g,
            l.ln_trunk,
            &w.d_t1,
            m_seats,
            &w.ln_trunk_norm,
            &w.ln_trunk_inv_std,
            &w.ln_trunk_m,
            &mut w.d_t1_pre,
        );
        gate_inplace(&mut w.d_t1_pre, &w.t1_pre_m);

        let tin = cfg.trunk_in();
        w.d_trunk_in.resize(m_seats * tin, 0.0);
        w.d_trunk_in.fill(0.0);
        dense_bwd(
            lv,
            p,
            g,
            l.trunk1,
            &w.trunk_in,
            &w.d_t1_pre,
            m_seats,
            Some(&mut w.d_trunk_in),
        )?;

        w.d_seat_emb.resize(m_seats * ds, 0.0);
        w.d_seat_emb.fill(0.0);
        w.d_seat_ctx.resize(ds, 0.0);
        w.d_seat_ctx.fill(0.0);
        let lat_len = k * d;
        for r in 0..m_seats {
            let src = &w.d_trunk_in[r * tin..(r + 1) * tin];
            let se = &mut w.d_seat_emb[r * ds..(r + 1) * ds];
            for j in 0..ds {
                se[j] += src[GAME3_DIM + j];
                w.d_seat_ctx[j] += src[GAME3_DIM + ds + j];
            }
            for j in 0..lat_len {
                w.d_lat2[j] += src[GAME3_DIM + 2 * ds + j];
            }
        }
        let inv_m = 1.0 / m_seats as f32;
        for r in 0..m_seats {
            let se = &mut w.d_seat_emb[r * ds..(r + 1) * ds];
            for (dst, &dc) in se.iter_mut().zip(&w.d_seat_ctx) {
                *dst += dc * inv_m;
            }
        }
        gate_inplace(&mut w.d_seat_emb, &w.seat_emb_m);
        dense_bwd(
            lv,
            p,
            g,
            l.seat_enc,
            &w.seats_f,
            &w.d_seat_emb,
            m_seats,
            None,
        )?;
    }

    // 3. Perceiver / ISAB latent FFN backward
    w.d_ln_ffn_in.resize(k * d, 0.0);
    w.d_ln_ffn_in.fill(0.0);
    ln_bwd(
        p,
        g,
        l.ln_ffn,
        &w.d_lat2,
        k,
        &w.ln_ffn_norm,
        &w.ln_ffn_inv_std,
        &w.ln_ffn_m,
        &mut w.d_ln_ffn_in,
    );

    w.d_lat1.resize(k * d, 0.0);
    w.d_lat1.copy_from_slice(&w.d_ln_ffn_in);
    w.d_ffn2_out.resize(k * d, 0.0);
    w.d_ffn2_out.copy_from_slice(&w.d_ln_ffn_in);
    gate_inplace(&mut w.d_ffn2_out, &w.ffn2_m);

    w.d_ffn1_h.resize(k * 2 * d, 0.0);
    w.d_ffn1_h.fill(0.0);
    dense_bwd(
        lv,
        p,
        g,
        l.ffn2,
        &w.ffn1_h,
        &w.d_ffn2_out,
        k,
        Some(&mut w.d_ffn1_h),
    )?;
    gate_inplace(&mut w.d_ffn1_h, &w.ffn1_m);
    dense_bwd(
        lv,
        p,
        g,
        l.ffn1,
        &w.lat1,
        &w.d_ffn1_h,
        k,
        Some(&mut w.d_lat1),
    )?;

    // 4. Post-attention LayerNorm + Cross-Attention backward
    w.d_ln_attn_in.resize(k * d, 0.0);
    w.d_ln_attn_in.fill(0.0);
    ln_bwd(
        p,
        g,
        l.ln_attn,
        &w.d_lat1,
        k,
        &w.ln_attn_norm,
        &w.ln_attn_inv_std,
        &w.ln_attn_m,
        &mut w.d_ln_attn_in,
    );

    // Residual `+ Q`
    {
        let dq = g.slice_mut(l.latents);
        for (dst, &src) in dq.iter_mut().zip(&w.d_ln_attn_in) {
            *dst += src;
        }
    }

    if n_obj > 0 {
        w.d_o_out.resize(k * d, 0.0);
        w.d_o_out.copy_from_slice(&w.d_ln_attn_in);
        gate_inplace(&mut w.d_o_out, &w.o_out_m);

        w.d_attn_out.resize(k * d, 0.0);
        w.d_attn_out.fill(0.0);
        dense_bwd(
            lv,
            p,
            g,
            l.o_proj,
            &w.attn_out,
            &w.d_o_out,
            k,
            Some(&mut w.d_attn_out),
        )?;

        let obj_len = n_obj * d;
        w.d_k_obj.resize(obj_len, 0.0);
        w.d_k_obj.fill(0.0);
        w.d_v_obj.resize(obj_len, 0.0);
        w.d_v_obj.fill(0.0);
        w.dscores_tmp.resize(n_obj, 0.0);

        let scale = attn_scale(cfg.attn_shift);
        let q_lat = p.slice(l.latents);
        let dq = g.slice_mut(l.latents);

        for h in 0..heads {
            let off = h * d_head;
            for ki in 0..k {
                let w_off = (h * k + ki) * n_obj;
                let w_slice = &w.attn_w[w_off..w_off + n_obj];
                let mut dot_w_dw = 0.0f32;
                for (n, &wn) in w_slice.iter().enumerate() {
                    let mut dw = 0.0f32;
                    for j in 0..d_head {
                        let col = off + j;
                        let da = w.d_attn_out[ki * d + col];
                        dw += da * w.v_obj[n * d + col];
                        w.d_v_obj[n * d + col] += wn * da;
                    }
                    w.dscores_tmp[n] = dw;
                    dot_w_dw += wn * dw;
                }
                let q_base = ki * d + off;
                for (n, &wn) in w_slice.iter().enumerate() {
                    let ds_val = scale * wn * (w.dscores_tmp[n] - dot_w_dw);
                    let k_base = n * d + off;
                    for j in 0..d_head {
                        dq[q_base + j] += ds_val * w.k_obj[k_base + j];
                        w.d_k_obj[k_base + j] += ds_val * q_lat[q_base + j];
                    }
                }
            }
        }

        gate_inplace(&mut w.d_k_obj, &w.k_obj_m);
        gate_inplace(&mut w.d_v_obj, &w.v_obj_m);
        dense_bwd(
            lv,
            p,
            g,
            l.k_proj,
            &w.obj_emb,
            &w.d_k_obj,
            n_obj,
            Some(&mut w.d_obj_emb),
        )?;
        dense_bwd(
            lv,
            p,
            g,
            l.v_proj,
            &w.obj_emb,
            &w.d_v_obj,
            n_obj,
            Some(&mut w.d_obj_emb),
        )?;
        gate_inplace(&mut w.d_obj_emb, &w.obj_emb_m);
        dense_bwd(lv, p, g, l.obj_in, &w.objs_f, &w.d_obj_emb, n_obj, None)?;
    }

    Ok(loss)
}
