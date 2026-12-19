//! Batched shard forward pass for `mlp/3`: stacks objects, seats, and options
//! across a batch/shard into single dense GEMMs (and 3 bucketed routed
//! policy-head GEMMs) while matching sample-by-sample [`super::forward`] bit for bit.

use core::f64::consts::LN_2;

use gx_encode::rows::v3::{GROUPS3, NO_OBJ, NO_SEAT, OPT3_DIM, PLACES3, SEATS3};
use gx_infer::mlp3::route_policy_head;
use gx_simd::Level;
use gx_simd::f32 as k;

use crate::Error;
use crate::attn::param::DenseSpan;
use crate::input::{UNIT_LUT, expand_u7};
use crate::layer::{Shape, context, dense, pool, softmax_value_loss, softmax_xent_masked};
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::fwd::{
    Ctx, Mlp3Loss, Mlp3Work, Tbl, copy_or_zero, edges_iter, fill_seats_at, ln_fwd, two, zero,
};
use crate::mlp3::input::{Mlp3Input, Mlp3Target};
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::{Mlp3Quant, QDense};

/// Reusable scratch buffers for batched shard forward passes (and upcoming
/// batched shard backward passes).
#[derive(Clone, Debug, Default)]
pub struct BatchWork {
    pub(crate) w: Mlp3Work,
    pub(crate) obj_off: Vec<usize>,
    pub(crate) seat_off: Vec<usize>,
    pub(crate) opt_off: Vec<usize>,
    pub(crate) head_of: Vec<u8>,
    pub(crate) ints: Vec<f32>,
    pub(crate) head_x: Vec<f32>,
    pub(crate) losses: Vec<Mlp3Loss>,
}

impl BatchWork {
    /// Returns `(loss, val_probs, pol_logits)` for sample `i` from the last [`forward_batch`].
    #[inline]
    pub fn sample_out(&self, i: usize) -> (Mlp3Loss, &[f32], &[f32]) {
        let (sa, sb) = (self.seat_off[i], self.seat_off[i + 1]);
        let (ca, cb) = (self.opt_off[i], self.opt_off[i + 1]);
        let (vp, pl) = (&self.w.val_probs[sa..sb], &self.w.pol_logits[ca..cb]);
        (self.losses[i], vp, pl)
    }
}

pub(crate) fn build_offsets(
    xs: &[Mlp3Input],
    ts: &[Mlp3Target<'_>],
    all_opts: bool,
    bw: &mut BatchWork,
) {
    for v in [&mut bw.obj_off, &mut bw.seat_off, &mut bw.opt_off] {
        v.clear();
        v.push(0);
    }
    bw.head_of.clear();
    let (mut o, mut s, mut c) = (0usize, 0usize, 0usize);
    for (x, t) in xs.iter().zip(ts) {
        (o, s) = (o + x.objs, s + x.seats);
        let mut hd = u8::MAX;
        if x.opts > 0 && (all_opts || t.policy.len() == x.opts) {
            c += x.opts;
            hd = route_policy_head(&x.opt[..OPT3_DIM]) as u8;
        }
        bw.head_of.push(hd);
        bw.obj_off.push(o);
        bw.seat_off.push(s);
        bw.opt_off.push(c);
    }
}

fn head_logits(
    ctx: Ctx<'_>,
    (sp, qd): (DenseSpan, Option<&QDense>),
    (x, xu, m): (&[f32], &[u8], usize),
    (acc, out): (&mut Vec<i32>, &mut [f32]),
) -> Result<(), Error> {
    if let Some(qd) = qd {
        acc.resize(m, 0);
        qd.dense.acc(ctx.lv, xu, m, acc)?;
        let f = (LN_2 / two(qd.shift)) as f32;
        for (d, &a) in out.iter_mut().zip(acc.iter()) {
            *d = a as f32 * f;
        }
    } else {
        let (w, b) = ctx.p.dense(sp);
        dense(ctx.lv, w, b, x, Shape { m, k: sp.k, n: 1 }, out)?;
    }
    Ok(())
}

fn pack_objs(
    lv: Level,
    (q, need_f32, obj_w): (bool, bool, usize),
    xs: &[Mlp3Input],
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (m, w) = (*bw.obj_off.last().unwrap_or(&0) * obj_w, &mut bw.w);
    if !q {
        w.objs_f.resize(m, 0.0);
    } else {
        w.qsc.xu.resize(m, 0);
    }
    for (i, x) in xs.iter().enumerate() {
        let (a, src) = (bw.obj_off[i] * obj_w, &x.feats[..x.objs * obj_w]);
        if !q {
            k::expand_u7(lv, src, &mut w.objs_f[a..a + src.len()])?;
        } else {
            for (d, &b) in w.qsc.xu[a..a + src.len()].iter_mut().zip(src) {
                *d = b & 0x7f;
            }
        }
    }
    if q && need_f32 {
        w.objs_f.resize(m, 0.0);
        k::expand_u7(lv, &w.qsc.xu, &mut w.objs_f)?;
    }
    Ok(())
}

fn pool_edges_one(
    ctx: Ctx<'_>,
    (sh, d, oa, ob): (u8, usize, usize, usize),
    (x, ints): (&Mlp3Input, &[f32]),
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (n, qat, a, b) = (ob - oa, ctx.qat(), oa * d, ob * d);
    let raw = if qat { &ints[a..b] } else { &w.obj_raw[a..b] };
    zero(&mut w.tmp, n * d);
    if sh == 0 {
        w.edge_deg[oa..ob].fill(0);
    } else {
        w.tmp.copy_from_slice(raw);
    }
    edges_iter(x, n, |s, dst| {
        let _ = ctx.add(&raw[s * d..(s + 1) * d], &mut w.tmp[dst * d..(dst + 1) * d]);
        if sh == 0 {
            w.edge_deg[oa + dst] = w.edge_deg[oa + dst].saturating_add(1);
        }
    });
    if sh != 0 {
        return ctx.narrow(&w.tmp, sh, &mut w.obj_emb[a..b], &mut w.edge_m[a..b]);
    }
    for (i, &deg_u) in w.edge_deg[oa..ob].iter().enumerate() {
        let (j0, j1, r0, r1) = (i * d, (i + 1) * d, (oa + i) * d, (oa + i + 1) * d);
        let (dst, own, sum) = (&mut w.obj_emb[r0..r1], &w.obj_raw[r0..r1], &w.tmp[j0..j1]);
        if deg_u == 0 {
            dst.copy_from_slice(own);
        } else if qat {
            let (deg, half) = (i32::from(deg_u), i32::from(deg_u) / 2);
            for ((o, &rv), &s) in dst.iter_mut().zip(&raw[j0..j1]).zip(sum) {
                *o = UNIT_LUT[(((rv as i32 + (s as i32 + half) / deg + 1) >> 1) as usize).min(127)];
            }
        } else {
            let inv = 0.5 / f32::from(deg_u);
            for ((o, &rv), &s) in dst.iter_mut().zip(own).zip(sum) {
                *o = 0.5 * rv + inv * s;
            }
        }
    }
    Ok(())
}

fn pool_board_one(ctx: Ctx<'_>, i: usize, x: &Mlp3Input, bw: &mut BatchWork) -> Result<(), Error> {
    let (oa, ob, sa) = (bw.obj_off[i], bw.obj_off[i + 1], bw.seat_off[i]);
    let (c, w) = (ctx.p.layout.cfg, &mut bw.w);
    let (d, pw) = (c.d_obj, PLACES3 * c.d_obj);
    zero(&mut w.pools, GROUPS3 * d);
    zero(&mut w.total_pools, pw);
    zero(&mut w.seat_inc, SEATS3 * d);
    if oa < ob {
        let (a, b, grp) = (oa * d, ob * d, &x.groups[..ob - oa]);
        if c.edges_enabled() {
            pool_edges_one(ctx, (c.edge_shift, d, oa, ob), (x, &bw.ints), w)?;
            let emb_s = ctx.summed(&w.obj_emb[a..b], &mut w.qsc.ints);
            zero(&mut w.tmp, SEATS3 * d);
            for (j, &s) in x.obj_attack_seat.iter().enumerate().take(ob - oa) {
                let si = usize::from(s);
                if s != NO_SEAT && si < SEATS3 {
                    ctx.add(&emb_s[j * d..(j + 1) * d], &mut w.tmp[si * d..(si + 1) * d])?;
                }
            }
            let sm = &mut w.seat_inc_m[i * SEATS3 * d..(i + 1) * SEATS3 * d];
            ctx.narrow(&w.tmp, c.pool_shift, &mut w.seat_inc, sm)?;
            pool(ctx.lv, emb_s, d, grp, &mut w.pools)?;
        } else {
            let src = if ctx.qat() { &bw.ints } else { &w.obj_raw };
            pool(ctx.lv, &src[a..b], d, grp, &mut w.pools)?;
        }
        for ctrl in 0..=SEATS3 {
            ctx.add(&w.pools[ctrl * pw..(ctrl + 1) * pw], &mut w.total_pools)?;
        }
    }
    if x.seats > 0 {
        fill_seats_at(ctx, (x, sa), w)?;
    }
    Ok(())
}

pub(crate) fn fwd_board_batch(
    ctx: Ctx<'_>,
    need_f32: bool,
    xs: &[Mlp3Input],
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, c) = (ctx.p.layout, ctx.p.layout.cfg);
    let (d, pw, sin) = (c.d_obj, PLACES3 * c.d_obj, c.seat_in());
    let m_obj = *bw.obj_off.last().unwrap_or(&0);
    let m_seat = *bw.seat_off.last().unwrap_or(&0);
    pack_objs(ctx.lv, (ctx.qat(), need_f32, l.obj_dim()), xs, bw)?;
    let (w, ints) = (&mut bw.w, ctx.qat().then_some(&mut bw.ints));
    let (qo, tbl) = (ctx.q.map(|m| &m.obj_in), Tbl::Cards(xs, &bw.obj_off));
    let out = (&mut w.obj_raw, &mut w.obj_raw_m, ints, &mut w.qsc);
    ctx.act_into((l.obj_in, qo), (&w.objs_f, m_obj, true, tbl), out)?;
    w.obj_emb.resize(m_obj * d, 0.0);
    if !c.edges_enabled() {
        w.obj_emb.copy_from_slice(&w.obj_raw);
    } else if c.edge_shift == 0 {
        w.edge_deg.resize(m_obj, 0);
    } else {
        w.edge_m.resize(m_obj * d, false);
    }
    w.seat_in.resize(m_seat * sin, 0.0);
    w.own_m.resize(m_seat * pw, false);
    w.other_m.resize(m_seat * pw, false);
    zero(&mut w.seat_inc_m, xs.len() * SEATS3 * d);
    for (i, x) in xs.iter().enumerate() {
        pool_board_one(ctx, i, x, bw)?;
    }
    Ok(())
}

pub(crate) fn fwd_trunk_batch(
    ctx: Ctx<'_>,
    c: &Mlp3TrainCfg,
    (xs, ts): (&[Mlp3Input], &[Mlp3Target<'_>]),
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, cfg) = (ctx.p.layout, ctx.p.layout.cfg);
    let (m, dh, tin) = (*bw.seat_off.last().unwrap_or(&0), cfg.d_hid, cfg.trunk_in());
    if m == 0 {
        bw.w.val_logits.clear();
        bw.w.val_probs.clear();
        return Ok(());
    }
    let (qs, qt) = (ctx.q.map(|q| &q.seat_enc), ctx.q.map(|q| &q.trunk));
    let (w, ints) = (&mut bw.w, ctx.qat().then_some(&mut bw.ints));
    let o1 = (&mut w.seat_h, &mut w.seat_h_m, ints, &mut w.qsc);
    ctx.act_into((l.seat_enc, qs), (&w.seat_in, m, false, Tbl::None), o1)?;
    w.ctx_m.resize(xs.len() * dh, false);
    w.trunk_in.resize(m * tin, 0.0);
    w.ctx_u.resize(dh, 0.0);
    w.tmp.resize(dh, 0.0);
    for (i, x) in xs.iter().enumerate() {
        let (sa, sb) = (bw.seat_off[i], bw.seat_off[i + 1]);
        if sa == sb {
            continue;
        }
        let src = if ctx.qat() { &bw.ints } else { &w.seat_h };
        context(ctx.lv, &src[sa * dh..sb * dh], dh, &mut w.tmp)?;
        let cm = &mut w.ctx_m[i * dh..(i + 1) * dh];
        ctx.narrow(&w.tmp, cfg.ctx_shift, &mut w.ctx_u, cm)?;
        for sr in sa..sa + x.seats {
            let dst = &mut w.trunk_in[sr * tin..(sr + 1) * tin];
            dst[..dh].copy_from_slice(&w.seat_h[sr * dh..(sr + 1) * dh]);
            dst[dh..].copy_from_slice(&w.ctx_u);
        }
    }
    let o2 = (&mut w.t_pre, &mut w.t_pre_m, None, &mut w.qsc);
    ctx.act_into((l.trunk, qt), (&w.trunk_in, m, false, Tbl::None), o2)?;
    let t_pre = core::mem::take(&mut w.t_pre);
    ln_fwd(ctx, &t_pre, (m, dh), w);
    w.t_pre = t_pre;
    w.val_logits.resize(m, 0.0);
    let qv = ctx.q.map(|q| &q.val_head);
    let xi = (&w.trunk_out[..], &w.qsc.out[..], m);
    let vo = (&mut w.qsc.acc, &mut w.val_logits[..]);
    head_logits(ctx, (l.val_head, qv), xi, vo)?;
    let eps = c.val_smooth.clamp(0.0, 0.5);
    w.val_probs.resize(m, 0.0);
    w.d_val_logits.resize(m, 0.0);
    for (i, t) in ts.iter().enumerate() {
        let (sa, sb) = (bw.seat_off[i], bw.seat_off[i + 1]);
        let ms = sb - sa;
        if ms == 0 {
            continue;
        }
        w.tmp.resize(ms, 0.0);
        let has = t.value.len() == ms;
        if has {
            let uni = k::sum(ctx.lv, t.value) / ms as f32;
            for (d, &v) in w.tmp.iter_mut().zip(t.value) {
                *d = (1.0 - eps) * v + eps * uni;
            }
        } else {
            w.tmp.fill(0.0);
        }
        let (z, p) = (&w.val_logits[sa..sb], &mut w.val_probs[sa..sb]);
        let dz = &mut w.d_val_logits[sa..sb];
        let loss = softmax_value_loss(ctx.lv, z, &w.tmp, p, dz)?;
        if has {
            bw.losses[i].value = loss;
        } else {
            dz.fill(0.0);
        }
    }
    Ok(())
}

fn fill_pol1_one(ctx: Ctx<'_>, i: usize, x: &Mlp3Input, bw: &mut BatchWork) -> Result<(), Error> {
    let (ca, cb, sa) = (bw.opt_off[i], bw.opt_off[i + 1], bw.seat_off[i]);
    let c = ctx.p.layout.cfg;
    let (dh, dopt, pin, sh) = (c.d_hid, c.d_opt, c.pol1_in(), c.opt_shift);
    let (n, a, b, w) = (cb - ca, ca * dopt, cb * dopt, &mut bw.w);
    let src = if ctx.qat() { &bw.ints } else { &w.opt_h };
    context(ctx.lv, &src[a..b], dopt, &mut w.tmp)?;
    let oh = &w.opt_h[a..b];
    w.opt_max.copy_from_slice(&oh[..dopt]);
    let am = &mut w.opt_argmax[i * dopt..(i + 1) * dopt];
    am.fill(0);
    for j in 1..n {
        for (ch, &v) in oh[j * dopt..(j + 1) * dopt].iter().enumerate() {
            if v > w.opt_max[ch] {
                (w.opt_max[ch], am[ch]) = (v, j);
            }
        }
    }
    if sh != 0 {
        let mm = &mut w.opt_mean_m[i * dopt..(i + 1) * dopt];
        ctx.narrow(&w.tmp, sh, &mut w.opt_mean, mm)?;
    } else {
        let (ni, half, inv, qat) = (n as i32, (n as i32) / 2, 1.0 / n as f32, ctx.qat());
        for (dst, &s) in w.opt_mean.iter_mut().zip(&w.tmp) {
            let qi = ((s as i32 + half) / ni).clamp(0, 127) as usize;
            *dst = if qat { UNIT_LUT[qi] } else { s * inv };
        }
    }
    for j in 0..n {
        let dst = &mut w.pol1_in[(ca + j) * pin..(ca + j + 1) * pin];
        dst[..dopt].copy_from_slice(&oh[j * dopt..(j + 1) * dopt]);
        dst[dopt..2 * dopt].copy_from_slice(&w.opt_mean);
        dst[2 * dopt..3 * dopt].copy_from_slice(&w.opt_max);
        for (slot, ri) in x.opt_seats[j].into_iter().enumerate() {
            let sr = usize::from(ri);
            let idx = (ri != NO_SEAT && sr < x.seats).then_some(sa + sr);
            let sl = &mut dst[3 * dopt + slot * dh..3 * dopt + (slot + 1) * dh];
            copy_or_zero(sl, &w.trunk_out, idx, dh);
        }
    }
    Ok(())
}

pub(crate) fn gather_head<T: Copy>(
    (ho, offs): (&[u8], &[usize]),
    (h, w): (usize, usize),
    src: &[T],
    dst: &mut Vec<T>,
) {
    dst.clear();
    for (i, &hd) in ho.iter().enumerate() {
        if usize::from(hd) == h {
            dst.extend_from_slice(&src[offs[i] * w..offs[i + 1] * w]);
        }
    }
}

fn fwd_policy_heads(ctx: Ctx<'_>, m_opt: usize, bw: &mut BatchWork) -> Result<(), Error> {
    let (l, dpol, w) = (ctx.p.layout, ctx.p.layout.cfg.d_pol, &mut bw.w);
    let (ho, offs) = (&bw.head_of[..], &bw.opt_off[..]);
    let spans = [l.pol_priority, l.pol_target, l.pol_binary];
    w.pol_logits.resize(m_opt, 0.0);
    for (h, &sp) in spans.iter().enumerate() {
        let mut mh = 0usize;
        for (i, &hd) in ho.iter().enumerate() {
            mh += usize::from(usize::from(hd) == h) * (offs[i + 1] - offs[i]);
        }
        if mh == 0 {
            continue;
        }
        w.tmp.resize(mh, 0.0);
        let (hx, xu) = if mh == m_opt {
            (&w.pol1_h[..], &w.qsc.out[..])
        } else if ctx.qat() {
            gather_head((ho, offs), (h, dpol), &w.qsc.out, &mut w.qsc.xu);
            (&[][..], &w.qsc.xu[..])
        } else {
            gather_head((ho, offs), (h, dpol), &w.pol1_h, &mut bw.head_x);
            (&bw.head_x[..], &[][..])
        };
        let qd = ctx
            .q
            .map(|q| [&q.pol_priority, &q.pol_target, &q.pol_binary][h]);
        let out = if mh == m_opt {
            &mut w.pol_logits[..]
        } else {
            &mut w.tmp[..]
        };
        let vo = (&mut w.qsc.acc, out);
        head_logits(ctx, (sp, qd), (hx, xu, mh), vo)?;
        if mh != m_opt {
            let mut pos = 0usize;
            for (i, &hd) in ho.iter().enumerate() {
                if usize::from(hd) == h {
                    let (ca, cb) = (offs[i], offs[i + 1]);
                    w.pol_logits[ca..cb].copy_from_slice(&w.tmp[pos..pos + cb - ca]);
                    pos += cb - ca;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn fwd_policy_batch(
    ctx: Ctx<'_>,
    (xs, ts): (&[Mlp3Input], &[Mlp3Target<'_>]),
    bw: &mut BatchWork,
) -> Result<(), Error> {
    let (l, c) = (ctx.p.layout, ctx.p.layout.cfg);
    let m_opt = *bw.opt_off.last().unwrap_or(&0);
    if m_opt == 0 {
        bw.w.pol_logits.clear();
        bw.w.pol_probs.clear();
        return Ok(());
    }
    let (d, dopt, oin, pin, w) = (c.d_obj, c.d_opt, c.opt_in(), c.pol1_in(), &mut bw.w);
    w.opt_in.resize(m_opt * oin, 0.0);
    for (i, x) in xs.iter().enumerate() {
        let (ca, cb, oa) = (bw.opt_off[i], bw.opt_off[i + 1], bw.obj_off[i]);
        let ok =
            |oi: u16| (oi != NO_OBJ && usize::from(oi) < x.objs).then_some(oa + usize::from(oi));
        let pos = ok(x.posing_obj);
        for j in 0..cb - ca {
            let dst = &mut w.opt_in[(ca + j) * oin..(ca + j + 1) * oin];
            let src = &x.opt[j * OPT3_DIM..(j + 1) * OPT3_DIM];
            expand_u7(src, &mut dst[..OPT3_DIM]);
            let slots = [ok(x.refs[j][0]), ok(x.refs[j][1]), ok(x.refs[j][2]), pos];
            for (s, oi) in slots.into_iter().enumerate() {
                let sl = &mut dst[OPT3_DIM + s * d..OPT3_DIM + (s + 1) * d];
                copy_or_zero(sl, &w.obj_emb, oi, d);
            }
        }
    }
    let (qo, qp) = (ctx.q.map(|q| &q.opt_enc), ctx.q.map(|q| &q.pol1));
    let ints = ctx.qat().then_some(&mut bw.ints);
    let tbl = Tbl::Opts(xs, &bw.opt_off);
    let o1 = (&mut w.opt_h, &mut w.opt_h_m, ints, &mut w.qsc);
    ctx.act_into((l.opt_enc, qo), (&w.opt_in, m_opt, false, tbl), o1)?;
    w.pol1_in.resize(m_opt * pin, 0.0);
    w.opt_mean.resize(dopt, 0.0);
    w.opt_max.resize(dopt, 0.0);
    w.opt_mean_m.resize(xs.len() * dopt, false);
    w.opt_argmax.resize(xs.len() * dopt, 0);
    w.tmp.resize(dopt, 0.0);
    for (i, x) in xs.iter().enumerate() {
        if bw.opt_off[i] < bw.opt_off[i + 1] {
            fill_pol1_one(ctx, i, x, bw)?;
        }
    }
    let w = &mut bw.w;
    let o2 = (&mut w.pol1_h, &mut w.pol1_m, None, &mut w.qsc);
    ctx.act_into((l.pol1, qp), (&w.pol1_in, m_opt, false, Tbl::None), o2)?;
    fwd_policy_heads(ctx, m_opt, bw)?;
    let w = &mut bw.w;
    w.pol_probs.resize(m_opt, 0.0);
    w.d_pol_logits.resize(m_opt, 0.0);
    for (i, t) in ts.iter().enumerate() {
        let (ca, cb) = (bw.opt_off[i], bw.opt_off[i + 1]);
        if ca == cb {
            continue;
        }
        let (z, p) = (&w.pol_logits[ca..cb], &mut w.pol_probs[ca..cb]);
        let dz = &mut w.d_pol_logits[ca..cb];
        if t.policy.len() == cb - ca {
            bw.losses[i].policy = softmax_xent_masked(ctx.lv, z, t.policy, t.policy_mask, p, dz)?;
        } else {
            dz.fill(0.0);
            p.fill(0.0);
        }
    }
    Ok(())
}

/// Runs a batched forward pass over `xs` / `ts`, storing per-sample outputs in `bw`
/// (read via [`BatchWork::sample_out`]).
pub fn forward_batch(
    lv: Level,
    c: &Mlp3TrainCfg,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (xs, ts): (&[Mlp3Input], &[Mlp3Target<'_>]),
    bw: &mut BatchWork,
) -> Result<(), Error> {
    zero(&mut bw.losses, xs.len());
    build_offsets(xs, ts, true, bw);
    let ctx = Ctx { lv, p, q };
    fwd_board_batch(ctx, !ctx.qat(), xs, bw)?;
    fwd_trunk_batch(ctx, c, (xs, ts), bw)?;
    fwd_policy_batch(ctx, (xs, ts), bw)
}
