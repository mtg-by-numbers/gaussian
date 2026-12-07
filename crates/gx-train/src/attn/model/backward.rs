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

/// A LayerNorm's saved forward activations: the normalised inputs, each
/// row's inverse standard deviation and the output clamp's mask.
#[derive(Clone, Copy)]
struct LnSaved<'a> {
    norm: &'a [f32],
    inv_std: &'a [f32],
    mask: &'a [bool],
}

fn ln_backward_rows(
    dy: &[f32],
    rows: usize,
    dim: usize,
    gamma: &[f32],
    s: LnSaved<'_>,
    (dgamma, dbeta): (&mut [f32], &mut [f32]),
    dx: &mut [f32],
) {
    let LnSaved {
        norm,
        inv_std,
        mask,
    } = s;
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

/// Backward of one dense layer over `m` rows: `(x, dy)` are its saved input
/// and its output gradient; weight gradients go to `g`, the input's to `dx`.
fn dense_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    span: DenseSpan,
    (x, dy): (&[f32], &[f32]),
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

fn ln_bwd(
    p: &AttnParams,
    g: &mut AttnParams,
    span: LnSpan,
    dy: &[f32],
    rows: usize,
    s: LnSaved<'_>,
    dx: &mut [f32],
) {
    let (gamma, _) = p.ln(span);
    let (dg, db) = g.ln_mut(span);
    ln_backward_rows(dy, rows, span.dim, gamma, s, (dg, db), dx);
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
    let cfg = p.layout.cfg;
    let (k, d, ht) = (cfg.k_latents, cfg.d_model, cfg.h_trunk);
    let n_obj = x.objs;
    let m_seats = x.seats;
    let n_opts = x.opts;

    w.d_t2.resize(m_seats * ht, 0.0);
    w.d_t2.fill(0.0);
    w.d_obj_emb.resize(n_obj * d, 0.0);
    w.d_obj_emb.fill(0.0);

    // 1. Policy head + aux_opt_q backward
    if n_opts > 0 {
        policy_bwd(lv, c, p, x, t, w, g)?;
    }

    // 2. Value head + seat aux heads + trunk backward
    w.d_lat2.resize(k * d, 0.0);
    w.d_lat2.fill(0.0);
    if m_seats > 0 {
        value_bwd(lv, c, p, t, m_seats, w, g)?;
        if c.aux {
            seat_aux_bwd(lv, c, p, t, m_seats, w, g)?;
        }
        trunk_bwd(lv, p, g, m_seats, w)?;
    }

    // 3. Perceiver / ISAB latent FFN backward
    latent_ffn_bwd(lv, p, g, w)?;

    // 4. Post-attention LayerNorm + Cross-Attention backward
    cross_attention_bwd(lv, p, g, n_obj, w)?;

    Ok(loss)
}

/// The policy head's and `aux_opt_q`'s backward down to `pol1`'s input, then
/// through the option pools and `opt_in` into `d_t2` and `d_obj_emb`.
fn policy_bwd(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    x: &InputV3,
    t: &AttnTarget<'_>,
    w: &mut AttnWork,
    g: &mut AttnParams,
) -> Result<(), Error> {
    let l = p.layout;
    let n_opts = x.opts;
    let has_pol = t.policy.len() == n_opts && c.pol_w != 0.0;
    let q_cnt =
        if c.aux && c.aux_opt_q_w != 0.0 && t.opt_q.len() == n_opts && t.opt_q_mask.len() == n_opts
        {
            t.opt_q_mask.iter().filter(|&&b| b).count()
        } else {
            0
        };
    if !(has_pol || q_cnt > 0) {
        return Ok(());
    }
    w.d_pol1_h.resize(n_opts * l.cfg.d_pol, 0.0);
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
            (&w.pol1_h, &w.d_pol_logits),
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
            (&w.pol1_h, &w.d_aux),
            n_opts,
            Some(&mut w.d_pol1_h),
        )?;
    }

    gate_inplace(&mut w.d_pol1_h, &w.pol1_m);
    w.d_pol1_in.resize(n_opts * l.cfg.pol1_in(), 0.0);
    w.d_pol1_in.fill(0.0);
    dense_bwd(
        lv,
        p,
        g,
        l.pol1,
        (&w.pol1_in, &w.d_pol1_h),
        n_opts,
        Some(&mut w.d_pol1_in),
    )?;
    option_pool_bwd(lv, p, g, x, w)
}

/// From `pol1`'s input gradient back through the option rows, the mean and
/// max pools and `opt_in`, into `d_t2` (the viewer's row) and `d_obj_emb`.
fn option_pool_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    x: &InputV3,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let (ht, do_) = (l.cfg.h_trunk, l.cfg.d_opt);
    let n_opts = x.opts;
    let pol1_in_w = l.cfg.pol1_in();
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
    let opt_in_w = l.cfg.opt_in();
    w.d_opt_in_buf.resize(n_opts * opt_in_w, 0.0);
    w.d_opt_in_buf.fill(0.0);
    dense_bwd(
        lv,
        p,
        g,
        l.opt_in,
        (&w.opt_in_buf, &w.d_opt_emb),
        n_opts,
        Some(&mut w.d_opt_in_buf),
    )?;
    option_refs_bwd(x, (l.cfg.d_model, opt_in_w), w);
    Ok(())
}

/// Scatters each option row (`opt_in_w` wide)'s object-reference gradient into `d_obj_emb`.
fn option_refs_bwd(x: &InputV3, (d, opt_in_w): (usize, usize), w: &mut AttnWork) {
    let (n_obj, n_opts) = (x.objs, x.opts);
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

/// The value head's backward into `d_t2`, through the dropout mask.
fn value_bwd(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    t: &AttnTarget<'_>,
    m_seats: usize,
    w: &mut AttnWork,
    g: &mut AttnParams,
) -> Result<(), Error> {
    if !(t.value.len() == m_seats && c.val_w != 0.0) {
        return Ok(());
    }
    let ht = p.layout.cfg.h_trunk;
    for v in &mut w.d_val_logits {
        *v *= c.val_w;
    }
    w.d_t2_val.resize(m_seats * ht, 0.0);
    w.d_t2_val.fill(0.0);
    dense_bwd(
        lv,
        p,
        g,
        p.layout.val_head,
        (&w.t2_val, &w.d_val_logits),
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
    Ok(())
}

/// The seat-level `M4` aux heads' backward (`place2`, `surv`, `lead4`) into `d_t2`.
fn seat_aux_bwd(
    lv: Level,
    c: &AttnTrainCfg,
    p: &AttnParams,
    t: &AttnTarget<'_>,
    m_seats: usize,
    w: &mut AttnWork,
    g: &mut AttnParams,
) -> Result<(), Error> {
    let l = p.layout;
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
            (&w.t2, &w.d_aux),
            m_seats,
            Some(&mut w.d_t2),
        )?;
    }
    if t.surv.len() == m_seats && c.aux_surv_w != 0.0 {
        mse_grad(
            &mut w.d_aux,
            &w.aux_surv_pred,
            (c.aux_surv_w, t.surv),
            m_seats,
        );
        dense_bwd(
            lv,
            p,
            g,
            l.aux_surv,
            (&w.t2, &w.d_aux),
            m_seats,
            Some(&mut w.d_t2),
        )?;
    }
    if t.lead4.len() == m_seats && c.aux_lead4_w != 0.0 {
        mse_grad(
            &mut w.d_aux,
            &w.aux_lead4_pred,
            (c.aux_lead4_w, t.lead4),
            m_seats,
        );
        dense_bwd(
            lv,
            p,
            g,
            l.aux_lead4,
            (&w.t2, &w.d_aux),
            m_seats,
            Some(&mut w.d_t2),
        )?;
    }
    Ok(())
}

/// The gradient of `weight` times the mean squared error of `pred` against
/// `target` over `m_seats` rows, into `d_aux`.
fn mse_grad(d_aux: &mut Vec<f32>, pred: &[f32], (weight, target): (f32, &[f32]), m_seats: usize) {
    d_aux.resize(m_seats, 0.0);
    let scale = 2.0 * weight / m_seats as f32;
    for r in 0..m_seats {
        d_aux[r] = scale * (pred[r] - target[r]);
    }
}

/// The trunk's backward from `d_t2`: the clamped residual, `trunk2`, the trunk
/// LayerNorm, `trunk1`, then the trunk input rows into `d_lat2` and the seat
/// encoder.
fn trunk_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    m_seats: usize,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let ht = l.cfg.h_trunk;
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
        (&w.t1, &w.d_t2_raw),
        m_seats,
        Some(&mut w.d_t1),
    )?;

    w.d_t1_pre.resize(m_seats * ht, 0.0);
    w.d_t1_pre.fill(0.0);
    let saved = LnSaved {
        norm: &w.ln_trunk_norm,
        inv_std: &w.ln_trunk_inv_std,
        mask: &w.ln_trunk_m,
    };
    ln_bwd(p, g, l.ln_trunk, &w.d_t1, m_seats, saved, &mut w.d_t1_pre);
    gate_inplace(&mut w.d_t1_pre, &w.t1_pre_m);

    let tin = l.cfg.trunk_in();
    w.d_trunk_in.resize(m_seats * tin, 0.0);
    w.d_trunk_in.fill(0.0);
    dense_bwd(
        lv,
        p,
        g,
        l.trunk1,
        (&w.trunk_in, &w.d_t1_pre),
        m_seats,
        Some(&mut w.d_trunk_in),
    )?;
    seat_bwd(lv, p, g, m_seats, w)
}

/// From the trunk input rows' gradient into `d_lat2`, the seat context and
/// the seat embeddings, then the seat encoder's backward.
fn seat_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    m_seats: usize,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let ds = l.cfg.d_seat;
    let tin = l.cfg.trunk_in();
    w.d_seat_emb.resize(m_seats * ds, 0.0);
    w.d_seat_emb.fill(0.0);
    w.d_seat_ctx.resize(ds, 0.0);
    w.d_seat_ctx.fill(0.0);
    let lat_len = l.cfg.k_latents * l.cfg.d_model;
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
        (&w.seats_f, &w.d_seat_emb),
        m_seats,
        None,
    )
}

/// The latent FFN's backward: its LayerNorm, the residual, `ffn2` and `ffn1`
/// into `d_lat1`.
fn latent_ffn_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let (k, d) = (l.cfg.k_latents, l.cfg.d_model);
    w.d_ln_ffn_in.resize(k * d, 0.0);
    w.d_ln_ffn_in.fill(0.0);
    let saved = LnSaved {
        norm: &w.ln_ffn_norm,
        inv_std: &w.ln_ffn_inv_std,
        mask: &w.ln_ffn_m,
    };
    ln_bwd(p, g, l.ln_ffn, &w.d_lat2, k, saved, &mut w.d_ln_ffn_in);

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
        (&w.ffn1_h, &w.d_ffn2_out),
        k,
        Some(&mut w.d_ffn1_h),
    )?;
    gate_inplace(&mut w.d_ffn1_h, &w.ffn1_m);
    dense_bwd(
        lv,
        p,
        g,
        l.ffn1,
        (&w.lat1, &w.d_ffn1_h),
        k,
        Some(&mut w.d_lat1),
    )
}

/// The post-attention LayerNorm's and the `+ Q` residual's backward, then,
/// with objects, `o_proj`, the attention, the key and value projections and
/// `obj_in`.
fn cross_attention_bwd(
    lv: Level,
    p: &AttnParams,
    g: &mut AttnParams,
    n_obj: usize,
    w: &mut AttnWork,
) -> Result<(), Error> {
    let l = p.layout;
    let (k, d) = (l.cfg.k_latents, l.cfg.d_model);
    w.d_ln_attn_in.resize(k * d, 0.0);
    w.d_ln_attn_in.fill(0.0);
    let saved = LnSaved {
        norm: &w.ln_attn_norm,
        inv_std: &w.ln_attn_inv_std,
        mask: &w.ln_attn_m,
    };
    ln_bwd(p, g, l.ln_attn, &w.d_lat1, k, saved, &mut w.d_ln_attn_in);

    // Residual `+ Q`
    {
        let dq = g.slice_mut(l.latents);
        for (dst, &src) in dq.iter_mut().zip(&w.d_ln_attn_in) {
            *dst += src;
        }
    }

    if n_obj == 0 {
        return Ok(());
    }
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
        (&w.attn_out, &w.d_o_out),
        k,
        Some(&mut w.d_attn_out),
    )?;

    attention_heads_bwd(p, g, n_obj, w);

    gate_inplace(&mut w.d_k_obj, &w.k_obj_m);
    gate_inplace(&mut w.d_v_obj, &w.v_obj_m);
    dense_bwd(
        lv,
        p,
        g,
        l.k_proj,
        (&w.obj_emb, &w.d_k_obj),
        n_obj,
        Some(&mut w.d_obj_emb),
    )?;
    dense_bwd(
        lv,
        p,
        g,
        l.v_proj,
        (&w.obj_emb, &w.d_v_obj),
        n_obj,
        Some(&mut w.d_obj_emb),
    )?;
    gate_inplace(&mut w.d_obj_emb, &w.obj_emb_m);
    dense_bwd(lv, p, g, l.obj_in, (&w.objs_f, &w.d_obj_emb), n_obj, None)
}

/// The attention's backward per head and latent: the softmax and weighted
/// values into `d_v_obj`, `d_k_obj` and the latents' gradient in `g`.
fn attention_heads_bwd(p: &AttnParams, g: &mut AttnParams, n_obj: usize, w: &mut AttnWork) {
    let l = p.layout;
    let cfg = l.cfg;
    let (k, d, heads, d_head) = (cfg.k_latents, cfg.d_model, cfg.n_heads, cfg.d_head());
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
}
