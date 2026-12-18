//! Analytical backward pass for `mlp/3` (both `f32` and QAT straight-through).

use gx_encode::rows::v3::{
    GAME3_DIM, GROUPS3, NO_OBJ, NO_SEAT, OPT3_DIM, PLACES3, SEAT3_DIM, SEATS3,
};
use gx_infer::mlp::dims::{card_row, option_row};
use gx_simd::Level;
use gx_simd::f32 as k;

use crate::Error;
use crate::attn::param::DenseSpan;
use crate::layer::{Shape, dense_dx, narrow_back, pool_back, spread};
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::fwd::{Mlp3Loss, Mlp3Work, edges_iter, forward, policy_head_span};
use crate::mlp3::input::{Mlp3Input, Mlp3Target};
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;

/// Reusable backward scratch buffers embedded inside [`Mlp3Work`].
#[derive(Clone, Debug, Default)]
pub(crate) struct BwdScratch {
    pub(crate) d_trunk_out: Vec<f32>,
    pub(crate) d_obj_emb: Vec<f32>,
    pub(crate) d_pol1_h: Vec<f32>,
    pub(crate) d_pol1_in: Vec<f32>,
    pub(crate) d_opt_h: Vec<f32>,
    pub(crate) d_opt_mean: Vec<f32>,
    pub(crate) d_opt_max: Vec<f32>,
    pub(crate) d_opt_in: Vec<f32>,
    pub(crate) d_t_pre: Vec<f32>,
    pub(crate) d_trunk_in: Vec<f32>,
    pub(crate) d_seat_h: Vec<f32>,
    pub(crate) d_ctx: Vec<f32>,
    pub(crate) d_seat_in: Vec<f32>,
    pub(crate) d_pools: Vec<f32>,
    pub(crate) d_total: Vec<f32>,
    pub(crate) d_sinc: Vec<f32>,
    pub(crate) d_obj_raw: Vec<f32>,
    pub(crate) d_tmp: Vec<f32>,
}

pub(crate) fn zero(v: &mut Vec<f32>, n: usize) {
    v.clear();
    v.resize(n, 0.0);
}

pub(crate) fn add(lv: Level, src: &[f32], dst: &mut [f32]) -> Result<(), Error> {
    Ok(k::axpy(lv, 1.0, src, dst)?)
}

pub(crate) fn gate_buf(
    lv: Level,
    dx: &mut Vec<f32>,
    mask: &[bool],
    tmp: &mut Vec<f32>,
) -> Result<(), Error> {
    tmp.resize(dx.len(), 0.0);
    k::gate(lv, dx, mask, tmp)?;
    core::mem::swap(dx, tmp);
    Ok(())
}

pub(crate) fn dense_bwd(
    lv: Level,
    (p, g): (&Mlp3Params, &mut Mlp3Params),
    sp: DenseSpan,
    (x, dy, m): (&[f32], &[f32], usize),
    dx: Option<(&mut [f32], bool)>,
) -> Result<(), Error> {
    let ((w, _), (dw, db)) = (p.dense(sp), g.dense_mut(sp));
    let s = Shape {
        m,
        k: sp.k,
        n: sp.n,
    };
    let d = gx_simd::Dims {
        m: s.n,
        k: s.m,
        n: s.k,
    };
    k::gemm_tn(lv, dy, x, d, dw)?;
    k::sum_rows(lv, dy, s.n, db)?;
    if let Some((dx, set)) = dx {
        dense_dx(lv, w, dy, s, dx, set)?;
    }
    Ok(())
}

pub(crate) fn ln_bwd_rows(
    dy: &[f32],
    (rows, dim): (usize, usize),
    (p, g): (&Mlp3Params, &mut Mlp3Params),
    (norm, inv_std, mask): (&[f32], &[f32], &[bool]),
    dx: &mut [f32],
) {
    let ((gamma, _), (dg, db)) = (p.ln(p.layout.ln_trunk), g.ln_mut(p.layout.ln_trunk));
    let inv_d = 1.0 / dim as f32;
    for (r, &istd) in inv_std.iter().enumerate().take(rows) {
        let (base, mut s_dn, mut s_dnn) = (r * dim, 0.0f32, 0.0f32);
        for j in 0..dim {
            let idx = base + j;
            if mask[idx] {
                let (dp, n) = (dy[idx], norm[idx]);
                dg[j] += dp * n;
                db[j] += dp;
                let dn = dp * gamma[j];
                s_dn += dn;
                s_dnn += dn * n;
            }
        }
        let (m_dn, m_dnn) = (s_dn * inv_d, s_dnn * inv_d);
        for (j, &gv) in gamma.iter().enumerate().take(dim) {
            let idx = base + j;
            let dn = if mask[idx] { dy[idx] * gv } else { 0.0 };
            dx[idx] += istd * (dn - m_dn - norm[idx] * m_dnn);
        }
    }
}

fn bwd_opt_enc(
    lv: Level,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    x: &Mlp3Input,
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (l, cfg, n, n_obj) = (bp.layout, bp.layout.cfg, x.opts, x.objs);
    let (d, dopt, oin) = (cfg.d_obj, cfg.d_opt, cfg.opt_in());
    if cfg.opt_shift == 0 {
        let inv_n = 1.0 / n as f32;
        for j in 0..n {
            k::axpy(
                lv,
                inv_n,
                &w.bwd.d_opt_mean,
                &mut w.bwd.d_opt_h[j * dopt..(j + 1) * dopt],
            )?;
        }
    } else {
        w.bwd.d_tmp.resize(dopt, 0.0);
        narrow_back(
            lv,
            &w.bwd.d_opt_mean,
            cfg.opt_shift,
            &w.opt_mean_m,
            &mut w.bwd.d_tmp,
        )?;
        spread(lv, &w.bwd.d_tmp, &mut w.bwd.d_opt_h)?;
    }
    for (ch, &best_j) in w.opt_argmax.iter().enumerate().take(dopt) {
        w.bwd.d_opt_h[best_j * dopt + ch] += w.bwd.d_opt_max[ch];
    }
    gate_buf(lv, &mut w.bwd.d_opt_h, &w.opt_h_m, &mut w.bwd.d_tmp)?;

    let rows = cfg.opts as usize;
    if rows > 0 {
        let gt = g.slice_mut(l.opt_table);
        for (j, &(key, verb)) in x.opt_keys.iter().enumerate().take(n) {
            if let Some(r) = option_row(key, verb, rows) {
                add(
                    lv,
                    &w.bwd.d_opt_h[j * dopt..(j + 1) * dopt],
                    &mut gt[r * dopt..(r + 1) * dopt],
                )?;
            }
        }
    }
    w.bwd.d_opt_in.resize(n * oin, 0.0);
    dense_bwd(
        lv,
        (bp, g),
        l.opt_enc,
        (&w.opt_in, &w.bwd.d_opt_h, n),
        Some((&mut w.bwd.d_opt_in, true)),
    )?;
    if n_obj > 0 {
        let ok = |oi: u16| (oi != NO_OBJ && usize::from(oi) < n_obj).then_some(usize::from(oi));
        let pos = ok(x.posing_obj);
        for j in 0..n {
            let src = &w.bwd.d_opt_in[j * oin..(j + 1) * oin];
            for (slot, oi) in [ok(x.refs[j][0]), ok(x.refs[j][1]), ok(x.refs[j][2]), pos]
                .into_iter()
                .enumerate()
            {
                if let Some(idx) = oi {
                    let sl = &src[OPT3_DIM + slot * d..OPT3_DIM + (slot + 1) * d];
                    add(lv, sl, &mut w.bwd.d_obj_emb[idx * d..(idx + 1) * d])?;
                }
            }
        }
    }
    Ok(())
}

fn bwd_policy(
    lv: Level,
    pol_w: f32,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    (x, t): (&Mlp3Input, &Mlp3Target<'_>),
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (l, cfg, n, m) = (bp.layout, bp.layout.cfg, x.opts, x.seats);
    if n == 0 || t.policy.len() != n || pol_w == 0.0 {
        return Ok(());
    }
    let (dh, dopt, dpol, pin) = (cfg.d_hid, cfg.d_opt, cfg.d_pol, cfg.pol1_in());
    k::scale(lv, pol_w, &mut w.d_pol_logits);
    let head = policy_head_span(l, &x.opt[..OPT3_DIM]);
    w.bwd.d_pol1_h.resize(n * dpol, 0.0);
    dense_bwd(
        lv,
        (bp, g),
        head,
        (&w.pol1_h, &w.d_pol_logits, n),
        Some((&mut w.bwd.d_pol1_h, true)),
    )?;
    gate_buf(lv, &mut w.bwd.d_pol1_h, &w.pol1_m, &mut w.bwd.d_tmp)?;

    w.bwd.d_pol1_in.resize(n * pin, 0.0);
    dense_bwd(
        lv,
        (bp, g),
        l.pol1,
        (&w.pol1_in, &w.bwd.d_pol1_h, n),
        Some((&mut w.bwd.d_pol1_in, true)),
    )?;

    zero(&mut w.bwd.d_opt_h, n * dopt);
    zero(&mut w.bwd.d_opt_mean, dopt);
    zero(&mut w.bwd.d_opt_max, dopt);
    for j in 0..n {
        let src = &w.bwd.d_pol1_in[j * pin..(j + 1) * pin];
        add(
            lv,
            &src[..dopt],
            &mut w.bwd.d_opt_h[j * dopt..(j + 1) * dopt],
        )?;
        add(lv, &src[dopt..2 * dopt], &mut w.bwd.d_opt_mean)?;
        add(lv, &src[2 * dopt..3 * dopt], &mut w.bwd.d_opt_max)?;
        for (slot, ri) in x.opt_seats[j].into_iter().enumerate() {
            let sr = usize::from(ri);
            if ri != NO_SEAT && sr < m {
                let sl = &src[3 * dopt + slot * dh..3 * dopt + (slot + 1) * dh];
                add(lv, sl, &mut w.bwd.d_trunk_out[sr * dh..(sr + 1) * dh])?;
            }
        }
    }
    bwd_opt_enc(lv, (bp, g), x, w)
}

fn bwd_seat_pools(
    lv: Level,
    cfg: gx_infer::mlp3::Cfg,
    x: &Mlp3Input,
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (d, pw, sin, m, n_obj) = (
        cfg.d_obj,
        PLACES3 * cfg.d_obj,
        cfg.seat_in(),
        x.seats,
        x.objs,
    );
    let o0 = GAME3_DIM + SEAT3_DIM;
    let (o1, o2) = (o0 + pw, o0 + 2 * pw);
    zero(&mut w.bwd.d_pools, GROUPS3 * d);
    zero(&mut w.bwd.d_total, pw);
    w.bwd.d_tmp.resize(pw, 0.0);
    zero(&mut w.bwd.d_sinc, SEATS3 * d);

    for r in 0..m {
        let (src, p0, p1) = (
            &w.bwd.d_seat_in[r * sin..(r + 1) * sin],
            r * pw,
            (r + 1) * pw,
        );
        narrow_back(
            lv,
            &src[o1..o2],
            cfg.pool_shift,
            &w.other_m[p0..p1],
            &mut w.bwd.d_tmp,
        )?;
        add(lv, &w.bwd.d_tmp, &mut w.bwd.d_total)?;
        let s = usize::from(x.seat_ids[r]);
        if s < SEATS3 {
            let dst_p = &mut w.bwd.d_pools[s * pw..(s + 1) * pw];
            k::axpy(lv, -1.0, &w.bwd.d_tmp, dst_p)?;
            narrow_back(
                lv,
                &src[o0..o1],
                cfg.pool_shift,
                &w.own_m[p0..p1],
                &mut w.bwd.d_tmp,
            )?;
            add(lv, &w.bwd.d_tmp, dst_p)?;
            if cfg.edges_enabled() {
                add(lv, &src[o2..], &mut w.bwd.d_sinc[s * d..(s + 1) * d])?;
            }
        }
    }
    for ctrl in 0..=SEATS3 {
        add(
            lv,
            &w.bwd.d_total,
            &mut w.bwd.d_pools[ctrl * pw..(ctrl + 1) * pw],
        )?;
    }
    pool_back(
        lv,
        &w.bwd.d_pools,
        d,
        &x.groups[..n_obj],
        &mut w.bwd.d_obj_emb,
    )?;
    if cfg.edges_enabled() {
        w.bwd.d_tmp.resize(SEATS3 * d, 0.0);
        narrow_back(
            lv,
            &w.bwd.d_sinc,
            cfg.pool_shift,
            &w.seat_inc_m,
            &mut w.bwd.d_tmp,
        )?;
        for (i, &s) in x.obj_attack_seat.iter().enumerate().take(n_obj) {
            let si = usize::from(s);
            if s != NO_SEAT && si < SEATS3 {
                add(
                    lv,
                    &w.bwd.d_tmp[si * d..(si + 1) * d],
                    &mut w.bwd.d_obj_emb[i * d..(i + 1) * d],
                )?;
            }
        }
    }
    Ok(())
}

fn bwd_trunk(
    lv: Level,
    val_w: f32,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    (x, t): (&Mlp3Input, &Mlp3Target<'_>),
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (l, cfg, m, n_obj) = (bp.layout, bp.layout.cfg, x.seats, x.objs);
    if m == 0 {
        return Ok(());
    }
    let (dh, tin, sin) = (cfg.d_hid, cfg.trunk_in(), cfg.seat_in());
    if t.value.len() == m && val_w != 0.0 {
        k::scale(lv, val_w, &mut w.d_val_logits);
        dense_bwd(
            lv,
            (bp, g),
            l.val_head,
            (&w.trunk_out, &w.d_val_logits, m),
            Some((&mut w.bwd.d_trunk_out, false)),
        )?;
    }
    zero(&mut w.bwd.d_t_pre, m * dh);
    let ln_s = (&w.ln_norm[..], &w.ln_inv_std[..], &w.ln_m[..]);
    ln_bwd_rows(
        &w.bwd.d_trunk_out,
        (m, dh),
        (bp, g),
        ln_s,
        &mut w.bwd.d_t_pre,
    );
    gate_buf(lv, &mut w.bwd.d_t_pre, &w.t_pre_m, &mut w.bwd.d_tmp)?;

    w.bwd.d_trunk_in.resize(m * tin, 0.0);
    dense_bwd(
        lv,
        (bp, g),
        l.trunk,
        (&w.trunk_in, &w.bwd.d_t_pre, m),
        Some((&mut w.bwd.d_trunk_in, true)),
    )?;
    zero(&mut w.bwd.d_seat_h, m * dh);
    zero(&mut w.bwd.d_ctx, dh);
    for r in 0..m {
        let src = &w.bwd.d_trunk_in[r * tin..(r + 1) * tin];
        add(lv, &src[..dh], &mut w.bwd.d_seat_h[r * dh..(r + 1) * dh])?;
        add(lv, &src[dh..], &mut w.bwd.d_ctx)?;
    }
    w.bwd.d_tmp.resize(dh, 0.0);
    narrow_back(lv, &w.bwd.d_ctx, cfg.ctx_shift, &w.ctx_m, &mut w.bwd.d_tmp)?;
    spread(lv, &w.bwd.d_tmp, &mut w.bwd.d_seat_h)?;
    gate_buf(lv, &mut w.bwd.d_seat_h, &w.seat_h_m, &mut w.bwd.d_tmp)?;

    w.bwd.d_seat_in.resize(m * sin, 0.0);
    dense_bwd(
        lv,
        (bp, g),
        l.seat_enc,
        (&w.seat_in, &w.bwd.d_seat_h, m),
        Some((&mut w.bwd.d_seat_in, true)),
    )?;
    if n_obj > 0 {
        bwd_seat_pools(lv, cfg, x, w)?;
    }
    Ok(())
}

fn bwd_board(
    lv: Level,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    x: &Mlp3Input,
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (l, cfg, n_obj) = (bp.layout, bp.layout.cfg, x.objs);
    if n_obj == 0 {
        return Ok(());
    }
    let d = cfg.d_obj;
    zero(&mut w.bwd.d_obj_raw, n_obj * d);
    if !cfg.edges_enabled() {
        w.bwd.d_obj_raw.copy_from_slice(&w.bwd.d_obj_emb);
    } else if cfg.edge_shift == 0 {
        for (i, &deg_u) in w.edge_deg.iter().enumerate().take(n_obj) {
            let sc = if deg_u == 0 { 1.0 } else { 0.5 };
            k::axpy(
                lv,
                sc,
                &w.bwd.d_obj_emb[i * d..(i + 1) * d],
                &mut w.bwd.d_obj_raw[i * d..(i + 1) * d],
            )?;
        }
        edges_iter(x, n_obj, |s, dst| {
            let sc = 0.5 / f32::from(w.edge_deg[dst]);
            let _ = k::axpy(
                lv,
                sc,
                &w.bwd.d_obj_emb[dst * d..(dst + 1) * d],
                &mut w.bwd.d_obj_raw[s * d..(s + 1) * d],
            );
        });
    } else {
        w.bwd.d_tmp.resize(n_obj * d, 0.0);
        narrow_back(
            lv,
            &w.bwd.d_obj_emb,
            cfg.edge_shift,
            &w.edge_m,
            &mut w.bwd.d_tmp,
        )?;
        w.bwd.d_obj_raw.copy_from_slice(&w.bwd.d_tmp);
        edges_iter(x, n_obj, |s, dst| {
            let _ = add(
                lv,
                &w.bwd.d_tmp[dst * d..(dst + 1) * d],
                &mut w.bwd.d_obj_raw[s * d..(s + 1) * d],
            );
        });
    }
    gate_buf(lv, &mut w.bwd.d_obj_raw, &w.obj_raw_m, &mut w.bwd.d_tmp)?;

    let cards = cfg.cards as usize;
    if cards > 0 {
        let gt = g.slice_mut(l.card_table);
        for (i, &key) in x.keys.iter().enumerate().take(n_obj) {
            if let Some(r) = card_row(key, cards) {
                add(
                    lv,
                    &w.bwd.d_obj_raw[i * d..(i + 1) * d],
                    &mut gt[r * d..(r + 1) * d],
                )?;
            }
        }
    }
    dense_bwd(
        lv,
        (bp, g),
        l.obj_in,
        (&w.objs_f, &w.bwd.d_obj_raw, n_obj),
        None,
    )
}

/// Runs `mlp/3` forward (`f32` or exact-integer QAT when `q` is `Some`) and
/// accumulates analytical (or straight-through) gradients into `g`.
pub fn loss_grad(
    lv: Level,
    c: &Mlp3TrainCfg,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (x, t): (&Mlp3Input, &Mlp3Target<'_>),
    w: &mut Mlp3Work,
    g: &mut Mlp3Params,
) -> Result<Mlp3Loss, Error> {
    let loss = forward(lv, c, (p, q), (x, t), w)?;
    let bp = q.map_or(p, |qm| &qm.deq);
    let cfg = bp.layout.cfg;
    zero(&mut w.bwd.d_trunk_out, x.seats * cfg.d_hid);
    zero(&mut w.bwd.d_obj_emb, x.objs * cfg.d_obj);
    bwd_policy(lv, c.pol_w, (bp, g), (x, t), w)?;
    bwd_trunk(lv, c.val_w, (bp, g), (x, t), w)?;
    bwd_board(lv, (bp, g), x, w)?;
    Ok(loss)
}
