//! Batched shard backward pass for `mlp/3`: mirrors [`super::bwd`] over stacked
//! shard activations from [`super::batched`], matching sample-by-sample
//! [`super::loss_grad`] bit for bit across both `f32` and QAT straight-through.

use gx_encode::rows::v3::{
    GAME3_DIM, GROUPS3, NO_OBJ, NO_SEAT, OPT3_DIM, PLACES3, SEAT3_DIM, SEATS3,
};
use gx_infer::mlp::dims::{card_row, option_row};
use gx_simd::Level;
use gx_simd::f32 as k;

use crate::Error;
use crate::layer::{narrow_back, pool_back, spread};
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::batched::{
    BatchWork, build_offsets, fwd_board_batch, fwd_policy_batch, fwd_trunk_batch, gather_head,
};
use crate::mlp3::bwd::{add, dense_bwd, gate_buf, ln_bwd_rows, zero};
use crate::mlp3::fwd::{self, Ctx, Mlp3Loss, Mlp3Work, edges_iter};
use crate::mlp3::input::{Mlp3Input, Mlp3Target};
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;

fn bwd_policy_heads(
    lv: Level,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    m_opt: usize,
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, dpol, w) = (bp.layout, bp.layout.cfg.d_pol, &mut bw.w);
    let (ho, offs) = (&bw.head_of[..], &bw.opt_off[..]);
    let spans = [l.pol_priority, l.pol_target, l.pol_binary];
    w.bwd.d_pol1_h.resize(m_opt * dpol, 0.0);
    for (h, &sp) in spans.iter().enumerate() {
        let mut mh = 0usize;
        for (i, &hd) in ho.iter().enumerate() {
            mh += usize::from(usize::from(hd) == h) * (offs[i + 1] - offs[i]);
        }
        if mh == 0 {
            continue;
        }
        if mh == m_opt {
            let inp = (&w.pol1_h[..], &w.d_pol_logits[..], mh);
            dense_bwd(lv, (bp, g), sp, inp, Some((&mut w.bwd.d_pol1_h, true)))?;
            continue;
        }
        gather_head((ho, offs), (h, dpol), &w.pol1_h, &mut bw.head_x);
        gather_head((ho, offs), (h, 1), &w.d_pol_logits, &mut w.tmp);
        w.bwd.d_tmp.resize(mh * dpol, 0.0);
        let inp = (&bw.head_x[..], &w.tmp[..], mh);
        dense_bwd(lv, (bp, g), sp, inp, Some((&mut w.bwd.d_tmp, true)))?;
        let mut pos = 0usize;
        for (i, &hd) in ho.iter().enumerate() {
            if usize::from(hd) == h {
                let (ca, cb) = (offs[i], offs[i + 1]);
                let len = (cb - ca) * dpol;
                w.bwd.d_pol1_h[ca * dpol..cb * dpol].copy_from_slice(&w.bwd.d_tmp[pos..pos + len]);
                pos += len;
            }
        }
    }
    Ok(())
}

fn bwd_pol1_scatter_one(
    lv: Level,
    cfg: gx_infer::mlp3::Cfg,
    (i, ca, cb, sa): (usize, usize, usize, usize),
    x: &Mlp3Input,
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (dh, dopt, pin, n) = (cfg.d_hid, cfg.d_opt, cfg.pol1_in(), cb - ca);
    zero(&mut w.bwd.d_opt_mean, dopt);
    zero(&mut w.bwd.d_opt_max, dopt);
    for j in 0..n {
        let src = &w.bwd.d_pol1_in[(ca + j) * pin..(ca + j + 1) * pin];
        add(
            lv,
            &src[..dopt],
            &mut w.bwd.d_opt_h[(ca + j) * dopt..(ca + j + 1) * dopt],
        )?;
        add(lv, &src[dopt..2 * dopt], &mut w.bwd.d_opt_mean)?;
        add(lv, &src[2 * dopt..3 * dopt], &mut w.bwd.d_opt_max)?;
        for (slot, ri) in x.opt_seats[j].into_iter().enumerate() {
            let sr = usize::from(ri);
            if ri != NO_SEAT && sr < x.seats {
                let sl = &src[3 * dopt + slot * dh..3 * dopt + (slot + 1) * dh];
                add(
                    lv,
                    sl,
                    &mut w.bwd.d_trunk_out[(sa + sr) * dh..(sa + sr + 1) * dh],
                )?;
            }
        }
    }
    let doh = &mut w.bwd.d_opt_h[ca * dopt..cb * dopt];
    if cfg.opt_shift == 0 {
        let inv_n = 1.0 / n as f32;
        for j in 0..n {
            k::axpy(
                lv,
                inv_n,
                &w.bwd.d_opt_mean,
                &mut doh[j * dopt..(j + 1) * dopt],
            )?;
        }
    } else {
        w.bwd.d_tmp.resize(dopt, 0.0);
        let mm = &w.opt_mean_m[i * dopt..(i + 1) * dopt];
        narrow_back(lv, &w.bwd.d_opt_mean, cfg.opt_shift, mm, &mut w.bwd.d_tmp)?;
        spread(lv, &w.bwd.d_tmp, doh)?;
    }
    for (ch, &best_j) in w.opt_argmax[i * dopt..(i + 1) * dopt].iter().enumerate() {
        doh[best_j * dopt + ch] += w.bwd.d_opt_max[ch];
    }
    Ok(())
}

fn bwd_opt_obj_scatter(
    lv: Level,
    cfg: gx_infer::mlp3::Cfg,
    xs: &[Mlp3Input],
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (d, oin, w) = (cfg.d_obj, cfg.opt_in(), &mut bw.w);
    for (i, x) in xs.iter().enumerate() {
        let (ca, cb, oa) = (bw.opt_off[i], bw.opt_off[i + 1], bw.obj_off[i]);
        if ca == cb || x.objs == 0 {
            continue;
        }
        let ok =
            |oi: u16| (oi != NO_OBJ && usize::from(oi) < x.objs).then_some(oa + usize::from(oi));
        let pos = ok(x.posing_obj);
        for j in 0..cb - ca {
            let src = &w.bwd.d_opt_in[(ca + j) * oin..(ca + j + 1) * oin];
            let slots = [ok(x.refs[j][0]), ok(x.refs[j][1]), ok(x.refs[j][2]), pos];
            for (slot, oi) in slots.into_iter().enumerate() {
                if let Some(idx) = oi {
                    let sl = &src[OPT3_DIM + slot * d..OPT3_DIM + (slot + 1) * d];
                    add(lv, sl, &mut w.bwd.d_obj_emb[idx * d..(idx + 1) * d])?;
                }
            }
        }
    }
    Ok(())
}

fn bwd_policy_batch(
    lv: Level,
    pol_w: f32,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    xs: &[Mlp3Input],
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, cfg) = (bp.layout, bp.layout.cfg);
    let m_opt = *bw.opt_off.last().unwrap_or(&0);
    if m_opt == 0 || pol_w == 0.0 {
        return Ok(());
    }
    let (dopt, oin, pin) = (cfg.d_opt, cfg.opt_in(), cfg.pol1_in());
    k::scale(lv, pol_w, &mut bw.w.d_pol_logits);
    bwd_policy_heads(lv, (bp, g), m_opt, bw)?;
    let w = &mut bw.w;
    gate_buf(lv, &mut w.bwd.d_pol1_h, &w.pol1_m, &mut w.bwd.d_tmp)?;
    w.bwd.d_pol1_in.resize(m_opt * pin, 0.0);
    let inp1 = (&w.pol1_in[..], &w.bwd.d_pol1_h[..], m_opt);
    dense_bwd(
        lv,
        (bp, g),
        l.pol1,
        inp1,
        Some((&mut w.bwd.d_pol1_in, true)),
    )?;
    zero(&mut w.bwd.d_opt_h, m_opt * dopt);
    for (i, x) in xs.iter().enumerate() {
        let (ca, cb) = (bw.opt_off[i], bw.opt_off[i + 1]);
        if ca < cb {
            bwd_pol1_scatter_one(lv, cfg, (i, ca, cb, bw.seat_off[i]), x, w)?;
        }
    }
    gate_buf(lv, &mut w.bwd.d_opt_h, &w.opt_h_m, &mut w.bwd.d_tmp)?;
    let rows = cfg.opts as usize;
    if rows > 0 {
        let gt = g.slice_mut(l.opt_table);
        for (i, x) in xs.iter().enumerate() {
            let (ca, cb) = (bw.opt_off[i], bw.opt_off[i + 1]);
            for (j, &(key, verb)) in x.opt_keys.iter().enumerate().take(cb - ca) {
                if let Some(r) = option_row(key, verb, rows) {
                    let sl = &w.bwd.d_opt_h[(ca + j) * dopt..(ca + j + 1) * dopt];
                    add(lv, sl, &mut gt[r * dopt..(r + 1) * dopt])?;
                }
            }
        }
    }
    w.bwd.d_opt_in.resize(m_opt * oin, 0.0);
    let inp2 = (&w.opt_in[..], &w.bwd.d_opt_h[..], m_opt);
    dense_bwd(
        lv,
        (bp, g),
        l.opt_enc,
        inp2,
        Some((&mut w.bwd.d_opt_in, true)),
    )?;
    bwd_opt_obj_scatter(lv, cfg, xs, bw)
}

fn bwd_seat_pools_one(
    lv: Level,
    cfg: gx_infer::mlp3::Cfg,
    (i, oa, ob, sa, sb): (usize, usize, usize, usize, usize),
    x: &Mlp3Input,
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (d, pw, sin) = (cfg.d_obj, PLACES3 * cfg.d_obj, cfg.seat_in());
    let o0 = GAME3_DIM + SEAT3_DIM;
    let (o1, o2) = (o0 + pw, o0 + 2 * pw);
    zero(&mut w.bwd.d_pools, GROUPS3 * d);
    zero(&mut w.bwd.d_total, pw);
    w.bwd.d_tmp.resize(pw, 0.0);
    zero(&mut w.bwd.d_sinc, SEATS3 * d);
    for r in 0..sb - sa {
        let sr = sa + r;
        let (src, p0, p1) = (
            &w.bwd.d_seat_in[sr * sin..(sr + 1) * sin],
            sr * pw,
            (sr + 1) * pw,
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
    let dst_emb = &mut w.bwd.d_obj_emb[oa * d..ob * d];
    pool_back(lv, &w.bwd.d_pools, d, &x.groups[..ob - oa], dst_emb)?;
    if cfg.edges_enabled() {
        w.bwd.d_tmp.resize(SEATS3 * d, 0.0);
        let sm = &w.seat_inc_m[i * SEATS3 * d..(i + 1) * SEATS3 * d];
        narrow_back(lv, &w.bwd.d_sinc, cfg.pool_shift, sm, &mut w.bwd.d_tmp)?;
        for (j, &s) in x.obj_attack_seat.iter().enumerate().take(ob - oa) {
            let si = usize::from(s);
            if s != NO_SEAT && si < SEATS3 {
                add(
                    lv,
                    &w.bwd.d_tmp[si * d..(si + 1) * d],
                    &mut dst_emb[j * d..(j + 1) * d],
                )?;
            }
        }
    }
    Ok(())
}

fn bwd_trunk_batch(
    lv: Level,
    val_w: f32,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    xs: &[Mlp3Input],
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, cfg) = (bp.layout, bp.layout.cfg);
    let m = *bw.seat_off.last().unwrap_or(&0);
    if m == 0 {
        return Ok(());
    }
    let (dh, tin, sin, w) = (cfg.d_hid, cfg.trunk_in(), cfg.seat_in(), &mut bw.w);
    if val_w != 0.0 {
        k::scale(lv, val_w, &mut w.d_val_logits);
        let inp = (&w.trunk_out[..], &w.d_val_logits[..], m);
        dense_bwd(
            lv,
            (bp, g),
            l.val_head,
            inp,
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
    let inp1 = (&w.trunk_in[..], &w.bwd.d_t_pre[..], m);
    dense_bwd(
        lv,
        (bp, g),
        l.trunk,
        inp1,
        Some((&mut w.bwd.d_trunk_in, true)),
    )?;
    zero(&mut w.bwd.d_seat_h, m * dh);
    w.bwd.d_tmp.resize(dh, 0.0);
    for i in 0..xs.len() {
        let (sa, sb) = (bw.seat_off[i], bw.seat_off[i + 1]);
        if sa == sb {
            continue;
        }
        zero(&mut w.bwd.d_ctx, dh);
        for sr in sa..sb {
            let src = &w.bwd.d_trunk_in[sr * tin..(sr + 1) * tin];
            add(lv, &src[..dh], &mut w.bwd.d_seat_h[sr * dh..(sr + 1) * dh])?;
            add(lv, &src[dh..], &mut w.bwd.d_ctx)?;
        }
        let cm = &w.ctx_m[i * dh..(i + 1) * dh];
        narrow_back(lv, &w.bwd.d_ctx, cfg.ctx_shift, cm, &mut w.bwd.d_tmp)?;
        spread(lv, &w.bwd.d_tmp, &mut w.bwd.d_seat_h[sa * dh..sb * dh])?;
    }
    gate_buf(lv, &mut w.bwd.d_seat_h, &w.seat_h_m, &mut w.bwd.d_tmp)?;
    w.bwd.d_seat_in.resize(m * sin, 0.0);
    let inp2 = (&w.seat_in[..], &w.bwd.d_seat_h[..], m);
    dense_bwd(
        lv,
        (bp, g),
        l.seat_enc,
        inp2,
        Some((&mut w.bwd.d_seat_in, true)),
    )?;
    for (i, x) in xs.iter().enumerate() {
        let (oa, ob, sa, sb) = (
            bw.obj_off[i],
            bw.obj_off[i + 1],
            bw.seat_off[i],
            bw.seat_off[i + 1],
        );
        if oa < ob && sa < sb {
            bwd_seat_pools_one(lv, cfg, (i, oa, ob, sa, sb), x, w)?;
        }
    }
    Ok(())
}

fn bwd_board_batch(
    lv: Level,
    (bp, g): (&Mlp3Params, &mut Mlp3Params),
    xs: &[Mlp3Input],
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, cfg) = (bp.layout, bp.layout.cfg);
    let m_obj = *bw.obj_off.last().unwrap_or(&0);
    if m_obj == 0 {
        return Ok(());
    }
    let (d, w) = (cfg.d_obj, &mut bw.w);
    zero(&mut w.bwd.d_obj_raw, m_obj * d);
    if !cfg.edges_enabled() {
        w.bwd.d_obj_raw.copy_from_slice(&w.bwd.d_obj_emb);
    } else if cfg.edge_shift == 0 {
        for (i, &deg_u) in w.edge_deg.iter().enumerate().take(m_obj) {
            let sc = if deg_u == 0 { 1.0 } else { 0.5 };
            k::axpy(
                lv,
                sc,
                &w.bwd.d_obj_emb[i * d..(i + 1) * d],
                &mut w.bwd.d_obj_raw[i * d..(i + 1) * d],
            )?;
        }
        for (i, x) in xs.iter().enumerate() {
            let (oa, ob) = (bw.obj_off[i], bw.obj_off[i + 1]);
            edges_iter(x, ob - oa, |s, dst| {
                let sc = 0.5 / f32::from(w.edge_deg[oa + dst]);
                let src = &w.bwd.d_obj_emb[(oa + dst) * d..(oa + dst + 1) * d];
                let _ = k::axpy(
                    lv,
                    sc,
                    src,
                    &mut w.bwd.d_obj_raw[(oa + s) * d..(oa + s + 1) * d],
                );
            });
        }
    } else {
        w.bwd.d_tmp.resize(m_obj * d, 0.0);
        narrow_back(
            lv,
            &w.bwd.d_obj_emb,
            cfg.edge_shift,
            &w.edge_m,
            &mut w.bwd.d_tmp,
        )?;
        w.bwd.d_obj_raw.copy_from_slice(&w.bwd.d_tmp);
        for (i, x) in xs.iter().enumerate() {
            let (oa, ob) = (bw.obj_off[i], bw.obj_off[i + 1]);
            edges_iter(x, ob - oa, |s, dst| {
                let src = &w.bwd.d_tmp[(oa + dst) * d..(oa + dst + 1) * d];
                let _ = add(
                    lv,
                    src,
                    &mut w.bwd.d_obj_raw[(oa + s) * d..(oa + s + 1) * d],
                );
            });
        }
    }
    gate_buf(lv, &mut w.bwd.d_obj_raw, &w.obj_raw_m, &mut w.bwd.d_tmp)?;
    let cards = cfg.cards as usize;
    if cards > 0 {
        let gt = g.slice_mut(l.card_table);
        for (i, x) in xs.iter().enumerate() {
            let (oa, ob) = (bw.obj_off[i], bw.obj_off[i + 1]);
            for (j, &key) in x.keys.iter().enumerate().take(ob - oa) {
                if let Some(r) = card_row(key, cards) {
                    let sl = &w.bwd.d_obj_raw[(oa + j) * d..(oa + j + 1) * d];
                    add(lv, sl, &mut gt[r * d..(r + 1) * d])?;
                }
            }
        }
    }
    dense_bwd(
        lv,
        (bp, g),
        l.obj_in,
        (&w.objs_f, &w.bwd.d_obj_raw, m_obj),
        None,
    )
}

/// Runs a batched forward + backward pass over `xs` / `ts`, accumulating
/// analytical (or QAT straight-through) gradients into `g` and returning the
/// summed unweighted losses in sample order.
pub fn loss_grad_batch(
    lv: Level,
    c: &Mlp3TrainCfg,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (xs, ts): (&[Mlp3Input], &[Mlp3Target<'_>]),
    bw: &mut BatchWork,
    g: &mut Mlp3Params,
) -> Result<Mlp3Loss, Error> {
    fwd::zero(&mut bw.losses, xs.len());
    build_offsets(xs, ts, false, bw);
    let ctx = Ctx { lv, p, q };
    fwd_board_batch(ctx, true, xs, bw)?;
    fwd_trunk_batch(ctx, c, (xs, ts), bw)?;
    fwd_policy_batch(ctx, (xs, ts), bw)?;
    let bp = q.map_or(p, |qm| &qm.deq);
    let cfg = bp.layout.cfg;
    let m_seat = *bw.seat_off.last().unwrap_or(&0);
    let m_obj = *bw.obj_off.last().unwrap_or(&0);
    zero(&mut bw.w.bwd.d_trunk_out, m_seat * cfg.d_hid);
    zero(&mut bw.w.bwd.d_obj_emb, m_obj * cfg.d_obj);
    bwd_policy_batch(lv, c.pol_w, (bp, g), xs, bw)?;
    bwd_trunk_batch(lv, c.val_w, (bp, g), xs, bw)?;
    bwd_board_batch(lv, (bp, g), xs, bw)?;
    let mut acc = Mlp3Loss::default();
    for &loss in &bw.losses {
        acc.add_assign(loss);
    }
    Ok(acc)
}
