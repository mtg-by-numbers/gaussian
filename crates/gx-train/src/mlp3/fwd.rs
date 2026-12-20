//! Unified `f32` and exact-integer QAT forward pass for `mlp/3`.

use core::f64::consts::LN_2;

use gx_encode::rows::v3::{
    GAME3_DIM, GROUPS3, NO_OBJ, NO_SEAT, OPT3_DIM, PLACES3, SEAT3_DIM, SEATS3,
};
use gx_infer::mlp::dims::{card_row, option_row};
use gx_infer::mlp3::{Cfg, PolicyHead, route_policy_head};
use gx_simd::Level;
use gx_simd::f32::{self as k, RequantOut};

use crate::Error;
use crate::attn::param::DenseSpan;
use crate::input::{UNIT_LUT, expand_u7};
use crate::layer::{Shape, context, dense, narrow, pool, softmax_value_loss, softmax_xent_masked};
use crate::mlp3::{
    Mlp3TrainCfg,
    input::{Mlp3Input, Mlp3Target},
    param::{Mlp3Layout, Mlp3Params},
    quant::{Mlp3Quant, QDense},
};
use crate::quant::{ints_at, narrow as q_narrow};

pub(crate) const LN_EPS: f32 = 1e-5;

/// Unweighted scalar losses for one `mlp/3` sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mlp3Loss {
    pub value: f32,
    pub policy: f32,
}

impl Mlp3Loss {
    #[inline]
    pub fn total(&self, c: &Mlp3TrainCfg) -> f32 {
        c.val_w * self.value + c.pol_w * self.policy
    }
    #[inline]
    pub fn add_assign(&mut self, o: Mlp3Loss) {
        (self.value, self.policy) = (self.value + o.value, self.policy + o.policy);
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct QScratch {
    pub(crate) xu: Vec<u8>,
    pub(crate) acc: Vec<i32>,
    pub(crate) out: Vec<u8>,
    pub(crate) ints: Vec<f32>,
}

/// Reusable forward activations, clamp masks, and loss gradients for `mlp/3`.
#[derive(Clone, Debug, Default)]
pub struct Mlp3Work {
    pub(crate) objs_f: Vec<f32>,
    pub(crate) obj_raw: Vec<f32>,
    pub(crate) obj_raw_m: Vec<bool>,
    pub(crate) edge_deg: Vec<u16>,
    pub(crate) edge_m: Vec<bool>,
    pub(crate) obj_emb: Vec<f32>,
    pub(crate) seat_inc: Vec<f32>,
    pub(crate) seat_inc_m: Vec<bool>,
    pub(crate) pools: Vec<f32>,
    pub(crate) total_pools: Vec<f32>,
    pub(crate) own_m: Vec<bool>,
    pub(crate) other_m: Vec<bool>,
    pub(crate) seat_in: Vec<f32>,
    pub(crate) seat_h: Vec<f32>,
    pub(crate) seat_h_m: Vec<bool>,
    pub(crate) ctx_u: Vec<f32>,
    pub(crate) ctx_m: Vec<bool>,
    pub(crate) trunk_in: Vec<f32>,
    pub(crate) t_pre: Vec<f32>,
    pub(crate) t_pre_m: Vec<bool>,
    pub(crate) ln_norm: Vec<f32>,
    pub(crate) ln_inv_std: Vec<f32>,
    pub(crate) ln_m: Vec<bool>,
    pub(crate) trunk_out: Vec<f32>,
    pub val_logits: Vec<f32>,
    pub val_probs: Vec<f32>,
    pub(crate) d_val_logits: Vec<f32>,
    pub(crate) opt_in: Vec<f32>,
    pub(crate) opt_h: Vec<f32>,
    pub(crate) opt_h_m: Vec<bool>,
    pub(crate) opt_mean: Vec<f32>,
    pub(crate) opt_mean_m: Vec<bool>,
    pub(crate) opt_max: Vec<f32>,
    pub(crate) opt_argmax: Vec<usize>,
    pub(crate) pol1_in: Vec<f32>,
    pub(crate) pol1_h: Vec<f32>,
    pub(crate) pol1_m: Vec<bool>,
    pub pol_logits: Vec<f32>,
    pub pol_probs: Vec<f32>,
    pub(crate) d_pol_logits: Vec<f32>,
    pub(crate) tmp: Vec<f32>,
    pub(crate) qsc: QScratch,
    pub(crate) bwd: crate::mlp3::bwd::BwdScratch,
}

#[derive(Clone, Copy)]
pub(crate) enum Tbl<'a> {
    None,
    Cards(&'a [Mlp3Input], &'a [usize]),
    Opts(&'a [Mlp3Input], &'a [usize]),
}

#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub(crate) lv: Level,
    pub(crate) p: &'a Mlp3Params,
    pub(crate) q: Option<&'a Mlp3Quant>,
}

pub(crate) fn two(shift: u8) -> f64 {
    f64::from_bits((1023 + u64::from(shift)) << 52)
}

pub(crate) fn zero<T: Copy + Default>(v: &mut Vec<T>, n: usize) {
    v.clear();
    v.resize(n, T::default());
}

pub(crate) fn copy_or_zero(dst: &mut [f32], src: &[f32], idx: Option<usize>, w: usize) {
    match idx {
        Some(i) => dst.copy_from_slice(&src[i * w..(i + 1) * w]),
        None => dst.fill(0.0),
    }
}

fn for_tbl(
    c: &Cfg,
    tbl: Tbl<'_>,
    mut f: impl FnMut(usize, Option<usize>) -> Result<(), Error>,
) -> Result<(), Error> {
    match tbl {
        Tbl::Cards(xs, offs) if c.cards > 0 => {
            for (i, x) in xs.iter().enumerate() {
                let (a, b) = (offs[i], offs[i + 1]);
                for (j, &k) in x.keys.iter().enumerate().take(b - a) {
                    f(a + j, card_row(k, c.cards as usize))?;
                }
            }
        }
        Tbl::Opts(xs, offs) if c.opts > 0 => {
            for (i, x) in xs.iter().enumerate() {
                let (a, b) = (offs[i], offs[i + 1]);
                for (j, &(k, v)) in x.opt_keys.iter().enumerate().take(b - a) {
                    f(a + j, option_row(k, v, c.opts as usize))?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Visits every valid 1-hop directed edge `(src, dst)` in `x`.
pub(crate) fn edges_iter(x: &Mlp3Input, n: usize, mut f: impl FnMut(usize, usize)) {
    let pairs = x.obj_attached.iter().zip(&x.obj_blocking);
    for (i, (&att, &blk)) in pairs.enumerate().take(n) {
        for dst in [att, blk] {
            if dst != NO_OBJ && usize::from(dst) < n {
                f(i, usize::from(dst));
            }
        }
    }
    for &(sp, tg) in &x.targets {
        let (si, ti) = (usize::from(sp), usize::from(tg));
        if si < n && ti < n {
            f(si, ti);
            f(ti, si);
        }
    }
}

/// Selects the routed policy head span for a decision from `opt0_u7`.
pub(crate) fn policy_head_span(l: Mlp3Layout, opt0: &[u8]) -> DenseSpan {
    match route_policy_head(opt0) {
        PolicyHead::Priority => l.pol_priority,
        PolicyHead::Target => l.pol_target,
        PolicyHead::Binary => l.pol_binary,
    }
}

impl<'a> Ctx<'a> {
    pub(crate) fn qat(&self) -> bool {
        self.q.is_some()
    }
    pub(crate) fn add(&self, src: &[f32], dst: &mut [f32]) -> Result<(), Error> {
        Ok(k::axpy(self.lv, 1.0, src, dst)?)
    }
    pub(crate) fn narrow(
        &self,
        src: &[f32],
        sh: u8,
        y: &mut [f32],
        mk: &mut [bool],
    ) -> Result<(), Error> {
        if self.qat() {
            q_narrow(src, sh, y, mk);
        } else {
            narrow(self.lv, src, sh, y, mk)?;
        }
        Ok(())
    }
    pub(crate) fn summed<'b>(&self, x: &'b [f32], buf: &'b mut Vec<f32>) -> &'b [f32] {
        if self.qat() {
            ints_at(self.lv, x, buf);
            buf
        } else {
            x
        }
    }
    fn sum_rows(
        &self,
        (x, d): (&[f32], usize),
        (o, b): (&mut Vec<f32>, &mut Vec<f32>),
    ) -> Result<(), Error> {
        o.resize(d, 0.0);
        Ok(context(self.lv, self.summed(x, b), d, o)?)
    }
    pub(crate) fn act_into(
        &self,
        (sp, qd): (DenseSpan, Option<&QDense>),
        (x, m, from_xu, tbl): (&[f32], usize, bool, Tbl<'_>),
        (y, mask, ints, qsc): (
            &mut Vec<f32>,
            &mut Vec<bool>,
            Option<&mut Vec<f32>>,
            &mut QScratch,
        ),
    ) -> Result<(), Error> {
        let (l, c, k, n) = (self.p.layout, self.p.layout.cfg, sp.k, sp.n);
        let is_c = matches!(tbl, Tbl::Cards(..));
        y.resize(m * n, 0.0);
        mask.resize(m * n, false);
        if m == 0 {
            if let Some(iv) = ints {
                iv.clear();
            }
            return Ok(());
        }
        if let (Some(qm), Some(qd)) = (self.q, qd) {
            if !from_xu {
                qsc.xu.resize(x.len(), 0);
                k::to_u7(self.lv, x, &mut qsc.xu)?;
            }
            qsc.acc.resize(m * n, 0);
            qd.dense.acc(self.lv, &qsc.xu, m, &mut qsc.acc)?;
            let qt = if is_c { &qm.card_table } else { &qm.opt_table };
            for_tbl(&c, tbl, |i, r| {
                Ok(qt.table.add(self.lv, r, &mut qsc.acc[i * n..(i + 1) * n])?)
            })?;
            qsc.out.resize(m * n, 0);
            let ints = ints.map(|v| {
                v.resize(m * n, 0.0);
                v.as_mut_slice()
            });
            let req = RequantOut {
                out_u8: &mut qsc.out,
                y,
                mask,
                ints,
            };
            k::requant_act(self.lv, &qsc.acc, qd.mult, qd.shift, req)?;
        } else {
            let ((w, b), s) = (self.p.dense(sp), Shape { m, k, n });
            dense(self.lv, w, b, x, s, y)?;
            let ft = self.p.slice(if is_c { l.card_table } else { l.opt_table });
            for_tbl(&c, tbl, |i, r| match r {
                Some(r) => self.add(&ft[r * n..(r + 1) * n], &mut y[i * n..(i + 1) * n]),
                None => Ok(()),
            })?;
            for (v, mk) in y.iter_mut().zip(mask.iter_mut()) {
                (*mk, *v) = (*v > 0.0 && *v < 1.0, v.clamp(0.0, 1.0));
            }
        }
        Ok(())
    }

    fn act(
        &self,
        layer: (DenseSpan, Option<&QDense>),
        (x, m, tbl): (&[f32], usize, Tbl<'_>),
        (y, mask, qsc): (&mut Vec<f32>, &mut Vec<bool>, &mut QScratch),
    ) -> Result<(), Error> {
        self.act_into(layer, (x, m, false, tbl), (y, mask, None, qsc))
    }

    fn logits(
        &self,
        (sp, qd): (DenseSpan, Option<&QDense>),
        (x, m): (&[f32], usize),
        (out, qsc): (&mut Vec<f32>, &mut QScratch),
    ) -> Result<(), Error> {
        out.resize(m, 0.0);
        if let Some(qd) = qd {
            qsc.xu.resize(x.len(), 0);
            k::to_u7(self.lv, x, &mut qsc.xu)?;
            qsc.acc.resize(m, 0);
            qd.dense.acc(self.lv, &qsc.xu, m, &mut qsc.acc)?;
            let f = (LN_2 / two(qd.shift)) as f32;
            for (d, &a) in out.iter_mut().zip(&qsc.acc) {
                *d = a as f32 * f;
            }
        } else {
            let (w, b) = self.p.dense(sp);
            dense(self.lv, w, b, x, Shape { m, k: sp.k, n: 1 }, out)?;
        }
        Ok(())
    }
}

pub(crate) fn ln_fwd(ctx: Ctx<'_>, x: &[f32], (rows, dim): (usize, usize), w: &mut Mlp3Work) {
    let n = rows * dim;
    w.ln_norm.resize(n, 0.0);
    w.ln_inv_std.resize(rows, 0.0);
    w.ln_m.resize(n, false);
    w.trunk_out.resize(n, 0.0);
    let (gamma, beta) = ctx.q.map_or(ctx.p, |q| &q.deq).ln(ctx.p.layout.ln_trunk);
    let inv_d = 1.0 / dim as f32;
    for r in 0..rows {
        let (b, xr) = (r * dim, &x[r * dim..(r + 1) * dim]);
        let mean = xr.iter().copied().sum::<f32>() * inv_d;
        let var = xr.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() * inv_d;
        let inv_std = 1.0 / (var + LN_EPS).sqrt();
        w.ln_inv_std[r] = inv_std;
        for j in 0..dim {
            let norm = (xr[j] - mean) * inv_std;
            let pre = norm * gamma[j] + beta[j];
            (w.ln_norm[b + j], w.ln_m[b + j]) = (norm, pre > 0.0 && pre < 1.0);
            w.trunk_out[b + j] = pre.clamp(0.0, 1.0);
        }
    }
    if let Some(qm) = ctx.q {
        let qsc = &mut w.qsc;
        qsc.xu.resize(n, 0);
        let _ = k::to_u7(ctx.lv, x, &mut qsc.xu);
        qsc.acc.resize(dim, 0);
        qsc.out.resize(n, 0);
        for (xr, yr) in qsc.xu.chunks_exact(dim).zip(qsc.out.chunks_exact_mut(dim)) {
            for (d, &v) in qsc.acc.iter_mut().zip(xr) {
                *d = i32::from(v);
            }
            qm.ln_trunk.apply(&qsc.acc, yr);
        }
        expand_u7(&qsc.out, &mut w.trunk_out);
    }
}

fn pool_edges(
    ctx: Ctx<'_>,
    (sh, d): (u8, usize),
    x: &Mlp3Input,
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (n, qat) = (x.objs, ctx.qat());
    let raw = ctx.summed(&w.obj_raw, &mut w.qsc.ints);
    w.obj_emb.resize(n * d, 0.0);
    if sh == 0 {
        zero(&mut w.tmp, n * d);
        zero(&mut w.edge_deg, n);
    } else {
        w.tmp.resize(n * d, 0.0);
        w.tmp.copy_from_slice(raw);
    }
    edges_iter(x, n, |s, dst| {
        let _ = ctx.add(&raw[s * d..(s + 1) * d], &mut w.tmp[dst * d..(dst + 1) * d]);
        if sh == 0 {
            w.edge_deg[dst] = w.edge_deg[dst].saturating_add(1);
        }
    });
    if sh != 0 {
        w.edge_m.resize(n * d, false);
        return ctx.narrow(&w.tmp, sh, &mut w.obj_emb, &mut w.edge_m);
    }
    for (i, &deg_u) in w.edge_deg.iter().enumerate().take(n) {
        let (b, e) = (i * d, (i + 1) * d);
        let (dst, own, sum) = (&mut w.obj_emb[b..e], &w.obj_raw[b..e], &w.tmp[b..e]);
        if deg_u == 0 {
            dst.copy_from_slice(own);
        } else if qat {
            let (deg, half) = (i32::from(deg_u), i32::from(deg_u) / 2);
            for ((o, &rv), &s) in dst.iter_mut().zip(&raw[b..e]).zip(sum) {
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

fn fwd_board(ctx: Ctx<'_>, x: &Mlp3Input, w: &mut Mlp3Work) -> Result<(), Error> {
    let (l, c, n) = (ctx.p.layout, ctx.p.layout.cfg, x.objs);
    let (d, pw) = (c.d_obj, PLACES3 * c.d_obj);
    zero(&mut w.pools, GROUPS3 * d);
    zero(&mut w.total_pools, pw);
    zero(&mut w.seat_inc, SEATS3 * d);
    zero(&mut w.seat_inc_m, SEATS3 * d);
    if n == 0 {
        w.obj_emb.clear();
        return Ok(());
    }
    let layer = (l.obj_in, ctx.q.map(|m| &m.obj_in));
    let out = (&mut w.obj_raw, &mut w.obj_raw_m, &mut w.qsc);
    let tbl = Tbl::Cards(core::slice::from_ref(x), &[0, n]);
    ctx.act(layer, (&w.objs_f, n, tbl), out)?;
    if c.edges_enabled() {
        pool_edges(ctx, (c.edge_shift, d), x, w)?;
        let emb_s = ctx.summed(&w.obj_emb, &mut w.qsc.ints);
        zero(&mut w.tmp, SEATS3 * d);
        for (i, &s) in x.obj_attack_seat.iter().enumerate().take(n) {
            let si = usize::from(s);
            if s != NO_SEAT && si < SEATS3 {
                ctx.add(&emb_s[i * d..(i + 1) * d], &mut w.tmp[si * d..(si + 1) * d])?;
            }
        }
        ctx.narrow(&w.tmp, c.pool_shift, &mut w.seat_inc, &mut w.seat_inc_m)?;
    } else {
        w.obj_emb.resize(n * d, 0.0);
        w.obj_emb.copy_from_slice(&w.obj_raw);
    }
    let emb_s = ctx.summed(&w.obj_emb, &mut w.qsc.ints);
    pool(ctx.lv, emb_s, d, &x.groups[..n], &mut w.pools)?;
    for ctrl in 0..=SEATS3 {
        ctx.add(&w.pools[ctrl * pw..(ctrl + 1) * pw], &mut w.total_pools)?;
    }
    Ok(())
}

pub(crate) fn fill_seats_at(
    ctx: Ctx<'_>,
    (x, sa): (&Mlp3Input, usize),
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    let (c, m) = (ctx.p.layout.cfg, x.seats);
    let (d, pw, sin, sh) = (c.d_obj, PLACES3 * c.d_obj, c.seat_in(), c.pool_shift);
    let o0 = GAME3_DIM + SEAT3_DIM;
    let (o1, o2) = (o0 + pw, o0 + 2 * pw);
    w.tmp.resize(pw, 0.0);
    for r in 0..m {
        let sr = sa + r;
        let rf = &mut w.seat_in[sr * sin..(sr + 1) * sin];
        expand_u7(&x.game, &mut rf[..GAME3_DIM]);
        let s_row = &x.seat[r * SEAT3_DIM..(r + 1) * SEAT3_DIM];
        expand_u7(s_row, &mut rf[GAME3_DIM..o0]);
        let (p0, p1) = (sr * pw, (sr + 1) * pw);
        let (om, thm) = (&mut w.own_m[p0..p1], &mut w.other_m[p0..p1]);
        let s = usize::from(x.seat_ids[r]);
        let other = if s < SEATS3 {
            let own = &w.pools[s * pw..(s + 1) * pw];
            ctx.narrow(own, sh, &mut rf[o0..o1], om)?;
            w.tmp
                .iter_mut()
                .zip(&w.total_pools)
                .zip(own)
                .for_each(|((o, &t), &ow)| *o = t - ow);
            rf[o2..].copy_from_slice(&w.seat_inc[s * d..(s + 1) * d]);
            &w.tmp[..pw]
        } else {
            rf[o0..o1].fill(0.0);
            om.fill(false);
            rf[o2..].fill(0.0);
            &w.total_pools[..pw]
        };
        ctx.narrow(other, sh, &mut rf[o1..o2], thm)?;
    }
    Ok(())
}

fn val_loss(lv: Level, c: &Mlp3TrainCfg, tv: &[f32], w: &mut Mlp3Work) -> Result<f32, Error> {
    let m = w.val_logits.len();
    w.val_probs.resize(m, 0.0);
    w.d_val_logits.resize(m, 0.0);
    w.tmp.resize(m, 0.0);
    let has = tv.len() == m;
    if has {
        let (tot, eps) = (k::sum(lv, tv), c.val_smooth.clamp(0.0, 0.5));
        let uni = tot / m as f32;
        for (d, &v) in w.tmp.iter_mut().zip(tv) {
            *d = (1.0 - eps) * v + eps * uni;
        }
    } else {
        w.tmp.fill(0.0);
    }
    let (z, p, dz) = (&w.val_logits, &mut w.val_probs, &mut w.d_val_logits);
    let loss = softmax_value_loss(lv, z, &w.tmp, p, dz)?;
    if !has {
        dz.fill(0.0);
        return Ok(0.0);
    }
    Ok(loss)
}

fn fwd_trunk(
    ctx: Ctx<'_>,
    c: &Mlp3TrainCfg,
    (x, t): (&Mlp3Input, &Mlp3Target<'_>),
    w: &mut Mlp3Work,
) -> Result<f32, Error> {
    let (l, cfg, m) = (ctx.p.layout, ctx.p.layout.cfg, x.seats);
    let (dh, tin, pw) = (cfg.d_hid, cfg.trunk_in(), PLACES3 * cfg.d_obj);
    if m == 0 {
        w.val_logits.clear();
        w.val_probs.clear();
        return Ok(0.0);
    }
    w.seat_in.resize(m * cfg.seat_in(), 0.0);
    w.own_m.resize(m * pw, false);
    w.other_m.resize(m * pw, false);
    fill_seats_at(ctx, (x, 0), w)?;
    let (qs, qt) = (ctx.q.map(|q| &q.seat_enc), ctx.q.map(|q| &q.trunk));
    let o1 = (&mut w.seat_h, &mut w.seat_h_m, &mut w.qsc);
    ctx.act((l.seat_enc, qs), (&w.seat_in, m, Tbl::None), o1)?;
    ctx.sum_rows((&w.seat_h, dh), (&mut w.tmp, &mut w.qsc.ints))?;
    w.ctx_u.resize(dh, 0.0);
    w.ctx_m.resize(dh, false);
    ctx.narrow(&w.tmp, cfg.ctx_shift, &mut w.ctx_u, &mut w.ctx_m)?;
    w.trunk_in.resize(m * tin, 0.0);
    for r in 0..m {
        let dst = &mut w.trunk_in[r * tin..(r + 1) * tin];
        dst[..dh].copy_from_slice(&w.seat_h[r * dh..(r + 1) * dh]);
        dst[dh..].copy_from_slice(&w.ctx_u);
    }
    let o2 = (&mut w.t_pre, &mut w.t_pre_m, &mut w.qsc);
    ctx.act((l.trunk, qt), (&w.trunk_in, m, Tbl::None), o2)?;
    let t_pre = core::mem::take(&mut w.t_pre);
    ln_fwd(ctx, &t_pre, (m, dh), w);
    w.t_pre = t_pre;
    let qv = ctx.q.map(|q| &q.val_head);
    let o3 = (&mut w.val_logits, &mut w.qsc);
    ctx.logits((l.val_head, qv), (&w.trunk_out, m), o3)?;
    val_loss(ctx.lv, c, t.value, w)
}

fn fill_opt_in(p: &Mlp3Params, x: &Mlp3Input, w: &mut Mlp3Work) {
    let (c, n, n_obj) = (p.layout.cfg, x.opts, x.objs);
    let (d, oin) = (c.d_obj, c.opt_in());
    let ok = |oi: u16| (oi != NO_OBJ && usize::from(oi) < n_obj).then_some(usize::from(oi));
    let pos = ok(x.posing_obj);
    w.opt_in.resize(n * oin, 0.0);
    for j in 0..n {
        let dst = &mut w.opt_in[j * oin..(j + 1) * oin];
        let src = &x.opt[j * OPT3_DIM..(j + 1) * OPT3_DIM];
        expand_u7(src, &mut dst[..OPT3_DIM]);
        let slots = [ok(x.refs[j][0]), ok(x.refs[j][1]), ok(x.refs[j][2]), pos];
        for (s, oi) in slots.into_iter().enumerate() {
            let sl = &mut dst[OPT3_DIM + s * d..OPT3_DIM + (s + 1) * d];
            copy_or_zero(sl, &w.obj_emb, oi, d);
        }
    }
}

fn opt_pool(
    ctx: Ctx<'_>,
    (sh, n, dopt): (u8, usize, usize),
    w: &mut Mlp3Work,
) -> Result<(), Error> {
    ctx.sum_rows((&w.opt_h, dopt), (&mut w.tmp, &mut w.qsc.ints))?;
    w.opt_max.resize(dopt, 0.0);
    w.opt_max.copy_from_slice(&w.opt_h[..dopt]);
    zero(&mut w.opt_argmax, dopt);
    for j in 1..n {
        for (c, &v) in w.opt_h[j * dopt..(j + 1) * dopt].iter().enumerate() {
            if v > w.opt_max[c] {
                (w.opt_max[c], w.opt_argmax[c]) = (v, j);
            }
        }
    }
    w.opt_mean.resize(dopt, 0.0);
    w.opt_mean_m.resize(dopt, false);
    if sh != 0 {
        return ctx.narrow(&w.tmp, sh, &mut w.opt_mean, &mut w.opt_mean_m);
    }
    let (ni, half, inv, qat) = (n as i32, (n as i32) / 2, 1.0 / n as f32, ctx.qat());
    for (dst, &s) in w.opt_mean.iter_mut().zip(&w.tmp) {
        *dst = if qat {
            UNIT_LUT[((s as i32 + half) / ni).clamp(0, 127) as usize]
        } else {
            s * inv
        };
    }
    Ok(())
}

fn fill_pol1_in(p: &Mlp3Params, x: &Mlp3Input, w: &mut Mlp3Work) {
    let (c, n, m) = (p.layout.cfg, x.opts, x.seats);
    let (dh, dopt, pin) = (c.d_hid, c.d_opt, c.pol1_in());
    w.pol1_in.resize(n * pin, 0.0);
    for j in 0..n {
        let dst = &mut w.pol1_in[j * pin..(j + 1) * pin];
        dst[..dopt].copy_from_slice(&w.opt_h[j * dopt..(j + 1) * dopt]);
        dst[dopt..2 * dopt].copy_from_slice(&w.opt_mean);
        dst[2 * dopt..3 * dopt].copy_from_slice(&w.opt_max);
        for (slot, ri) in x.opt_seats[j].into_iter().enumerate() {
            let sr = usize::from(ri);
            let idx = (ri != NO_SEAT && sr < m).then_some(sr);
            let sl = &mut dst[3 * dopt + slot * dh..3 * dopt + (slot + 1) * dh];
            copy_or_zero(sl, &w.trunk_out, idx, dh);
        }
    }
}

fn fwd_policy(
    ctx: Ctx<'_>,
    (x, t): (&Mlp3Input, &Mlp3Target<'_>),
    w: &mut Mlp3Work,
) -> Result<f32, Error> {
    let (l, c, n) = (ctx.p.layout, ctx.p.layout.cfg, x.opts);
    if n == 0 {
        w.pol_logits.clear();
        w.pol_probs.clear();
        return Ok(0.0);
    }
    fill_opt_in(ctx.p, x, w);
    let (qo, qp) = (ctx.q.map(|q| &q.opt_enc), ctx.q.map(|q| &q.pol1));
    let o1 = (&mut w.opt_h, &mut w.opt_h_m, &mut w.qsc);
    let tbl = Tbl::Opts(core::slice::from_ref(x), &[0, n]);
    ctx.act((l.opt_enc, qo), (&w.opt_in, n, tbl), o1)?;
    opt_pool(ctx, (c.opt_shift, n, c.d_opt), w)?;
    fill_pol1_in(ctx.p, x, w);
    let o2 = (&mut w.pol1_h, &mut w.pol1_m, &mut w.qsc);
    ctx.act((l.pol1, qp), (&w.pol1_in, n, Tbl::None), o2)?;
    let head = policy_head_span(l, &x.opt[..OPT3_DIM]);
    let q_head = ctx.q.map(|qm| match route_policy_head(&x.opt[..OPT3_DIM]) {
        PolicyHead::Priority => &qm.pol_priority,
        PolicyHead::Target => &qm.pol_target,
        PolicyHead::Binary => &qm.pol_binary,
    });
    let o3 = (&mut w.pol_logits, &mut w.qsc);
    ctx.logits((head, q_head), (&w.pol1_h, n), o3)?;
    w.pol_probs.resize(n, 0.0);
    w.d_pol_logits.resize(n, 0.0);
    if t.policy.len() == n {
        let (z, p, dz) = (&w.pol_logits, &mut w.pol_probs, &mut w.d_pol_logits);
        let (tp, mk) = (t.policy, t.policy_mask);
        Ok(softmax_xent_masked(ctx.lv, z, tp, mk, p, dz)?)
    } else {
        w.d_pol_logits.fill(0.0);
        w.pol_probs.fill(0.0);
        Ok(0.0)
    }
}

/// Forward pass of `mlp/3` (exact integer QAT when `q` is `Some`, else `f32`).
pub fn forward(
    lv: Level,
    c: &Mlp3TrainCfg,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (x, t): (&Mlp3Input, &Mlp3Target<'_>),
    w: &mut Mlp3Work,
) -> Result<Mlp3Loss, Error> {
    let obj_w = p.obj_dim();
    w.objs_f.resize(x.objs * obj_w, 0.0);
    k::expand_u7(lv, &x.feats[..x.objs * obj_w], &mut w.objs_f)?;
    let ctx = Ctx { lv, p, q };
    fwd_board(ctx, x, w)?;
    let value = fwd_trunk(ctx, c, (x, t), w)?;
    let policy = fwd_policy(ctx, (x, t), w)?;
    Ok(Mlp3Loss { value, policy })
}
