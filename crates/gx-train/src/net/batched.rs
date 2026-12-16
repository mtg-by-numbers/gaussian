//! Batched shard forward and backward passes over multiple samples at once:
//! stacks all objects, seats and options across a shard into single GEMMs for
//! every dense layer while preserving bit-exact summation order with
//! sample-by-sample [`super::loss_grad`] / [`super::loss_grad_quant`].

use super::loss::{head_slice, value_head_slice};
use super::{Config, Loss, Work, logits, narrow, put, zero};
use crate::batch::Sample;
use crate::cards::{self, CARDS, OPTS};
use crate::input::{NO_OBJ, NO_SEAT, expand_u7};
use crate::layer::{self, Shape};
use crate::param::{Layer, Params};
use crate::quant::{QScratch, Quant, StackedOut};
use crate::{Error, finite};
use gx_infer::mlp::front::{GAME, GROUPS, OPTION, PLACES, SEAT};
use gx_infer::mlp::{OBJ, OWN};
use gx_simd::Level;
use gx_simd::f32 as k;

type TableSpec<'a> = (usize, &'a [Sample<'a>], &'a [usize]);
type Pq<'a> = (&'a Params, Option<&'a Quant>);
type Tri = (usize, usize, usize);

fn add_quant_table(lv: Level, q: &Quant, ts: TableSpec<'_>, acc: &mut [i32]) -> Result<(), Error> {
    let (t, samples, offs) = ts;
    if q.deq.dims.tables()[t].0 == 0 {
        return Ok(());
    }
    let (d, tbl) = (&q.deq.dims, &q.tables[t].1);
    let w = d.tables()[t].1;
    for (i, sample) in samples.iter().enumerate() {
        let (a, b) = (offs[i], offs[i + 1]);
        if a == b {
            continue;
        }
        let rows = cards::rows(d, t, sample.input);
        for (row, dst) in rows.zip(acc[a * w..b * w].chunks_exact_mut(w)) {
            tbl.add(lv, row, dst)?;
        }
    }
    Ok(())
}

fn add_float_table(lv: Level, p: &Params, ts: TableSpec<'_>, pre: &mut [f32]) -> Result<(), Error> {
    let (t, samples, offs) = ts;
    if p.dims.tables()[t].0 == 0 {
        return Ok(());
    }
    let w = p.dims.tables()[t].1;
    for (i, sample) in samples.iter().enumerate() {
        let (a, b) = (offs[i], offs[i + 1]);
        if a != b {
            cards::add(lv, p, t, sample.input, &mut pre[a * w..b * w])?;
        }
    }
    Ok(())
}

/// Stacked dense layer + optional per-sample card table additions + clamp.
fn act_batch(
    lv: Level,
    (p, q): Pq<'_>,
    (l, table): (Layer, Option<TableSpec<'_>>),
    (x, m): (&[f32], usize),
    (pre, qsc): (&mut Vec<f32>, &mut QScratch),
    (y, mask): (&mut Vec<f32>, &mut Vec<bool>),
) -> Result<(), Error> {
    let (k, n) = p.dims.dense()[l as usize];
    y.resize(m * n, 0.0);
    mask.resize(m * n, false);
    if m == 0 {
        return Ok(());
    }
    if let Some(q) = q {
        let ints = matches!(l, Layer::Obj | Layer::Seat).then_some(pre);
        let out = StackedOut { y, mask, ints };
        let add = |acc: &mut [i32]| match table {
            Some(ts) => add_quant_table(lv, q, ts, acc),
            None => Ok(()),
        };
        return if l == Layer::Obj {
            q.act_stacked_from_xu(lv, l, m, out, qsc, add)
        } else {
            q.act_stacked(lv, l, (x, m), out, qsc, add)
        };
    }
    let (w, b) = p.layer(l);
    pre.resize(m * n, 0.0);
    layer::dense(lv, w, b, x, Shape { m, k, n }, pre)?;
    if let Some(ts) = table {
        add_float_table(lv, p, ts, pre)?;
    }
    layer::clamp(lv, pre, 1.0, y, mask)?;
    Ok(())
}

fn logits_batch(
    lv: Level,
    pq: Pq<'_>,
    l: Layer,
    (x, m): (&[f32], usize),
    qsc: &mut QScratch,
    out: &mut Vec<f32>,
) -> Result<(), Error> {
    if m == 0 {
        out.clear();
        return Ok(());
    }
    if let Some(q) = pq.1 {
        out.resize(m, 0.0);
        q.logits_from_last_u8(lv, l, m, out, qsc)
    } else {
        logits(lv, pq, l, x, m, qsc, out)
    }
}

fn back_layer(
    lv: Level,
    p: &Params,
    l: Layer,
    (x, dy, m): (&[f32], &[f32], usize),
    g: &mut Params,
    dx: Option<(&mut [f32], bool)>,
) -> Result<(), Error> {
    let (k, n) = p.dims.dense()[l as usize];
    let (wl, _) = p.layer(l);
    layer::dense_back_set(lv, wl, x, dy, Shape { m, k, n }, g.layer_mut(l), dx)?;
    Ok(())
}

pub(super) fn zero_layers(g: &mut Params, layers: &[Layer]) {
    for &l in layers {
        let (wl, bl) = g.layer_mut(l);
        wl.fill(0.0);
        bl.fill(0.0);
    }
}

fn build_offsets(samples: &[Sample<'_>], all_opts: bool, w: &mut Work) {
    for v in [&mut w.obj_off, &mut w.seat_off, &mut w.opt_off] {
        v.clear();
        v.push(0);
    }
    let (mut o, mut s, mut c) = (0usize, 0usize, 0usize);
    for x in samples {
        o += x.input.objs;
        s += x.input.seats;
        if all_opts || !x.target.policy.is_empty() {
            c += x.input.opts;
        }
        w.obj_off.push(o);
        w.seat_off.push(s);
        w.opt_off.push(c);
    }
}

fn pack_obj_feats(
    lv: Level,
    (q_on, need_f32): (bool, bool),
    samples: &[Sample<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let n = *w.obj_off.last().unwrap_or(&0) * OBJ;
    if q_on {
        w.qsc.xu.resize(n, 0);
        for (i, sample) in samples.iter().enumerate() {
            let (a, src) = (w.obj_off[i] * OBJ, &sample.input.feats);
            for (d, &b) in w.qsc.xu[a..a + src.len()].iter_mut().zip(src) {
                *d = b & 0x7f;
            }
        }
        if need_f32 {
            w.feats_f32.resize(n, 0.0);
            k::expand_u7(lv, &w.qsc.xu, &mut w.feats_f32)?;
        }
        return Ok(());
    }
    w.feats_f32.resize(n, 0.0);
    for (i, sample) in samples.iter().enumerate() {
        let (a, src) = (w.obj_off[i] * OBJ, &sample.input.feats);
        k::expand_u7(lv, src, &mut w.feats_f32[a..a + src.len()])?;
    }
    Ok(())
}

fn fill_seat_rows(
    lv: Level,
    c: &Config,
    (p, q): Pq<'_>,
    (sample, sa): (&Sample<'_>, usize),
    (pools, board_tmp): (&[f32], &[f32]),
    (seat_in, own_m): (&mut [f32], &mut [bool]),
) -> Result<(), Error> {
    let d = p.dims;
    let (own_w, seat_w, x) = (PLACES * d.emb, d.seat_in(), sample.input);
    let mut game_f = [0.0f32; GAME.len()];
    expand_u7(&x.game, &mut game_f);
    for r in 0..x.seats {
        let sr = sa + r;
        let srow = &mut seat_in[sr * seat_w..][..seat_w];
        let s_src = &x.seat[r * SEAT.len()..][..SEAT.len()];
        expand_u7(s_src, &mut srow[..SEAT.len()]);
        srow[SEAT.len()..OWN].fill(0.0);
        if let Some(id) = x.ids[r] {
            let (row, ps) = (&mut srow[OWN..d.game_at()], &pools[id * own_w..][..own_w]);
            let om = &mut own_m[sr * own_w..][..own_w];
            narrow(lv, q, ps, c.pool, row, om)?;
        } else {
            srow[OWN..d.game_at()].fill(0.0);
        }
        srow[d.game_at()..d.board()].copy_from_slice(&game_f);
        srow[d.board()..].copy_from_slice(board_tmp);
    }
    Ok(())
}

fn board_batch(
    lv: Level,
    c: &Config,
    pq: Pq<'_>,
    samples: &[Sample<'_>],
    all_opts: bool,
    w: &mut Work,
) -> Result<(), Error> {
    let (p, q) = pq;
    let (emb_w, own_w, seat_w) = (p.dims.emb, PLACES * p.dims.emb, p.dims.seat_in());
    let m = *w.obj_off.last().unwrap_or(&0);
    let seats = *w.seat_off.last().unwrap_or(&0);
    pack_obj_feats(lv, (q.is_some(), q.is_none() || !all_opts), samples, w)?;
    let tbl = Some((CARDS, samples, w.obj_off.as_slice()));
    let (sc, out) = ((&mut w.pre, &mut w.qsc), (&mut w.emb, &mut w.emb_m));
    act_batch(lv, pq, (Layer::Obj, tbl), (&w.feats_f32, m), sc, out)?;
    w.seat_in.resize(seats * seat_w, 0.0);
    w.own_m.resize(seats * own_w, false);
    w.board_m.resize(samples.len() * own_w, false);
    w.d[0].resize(own_w, 0.0);
    for (i, sample) in samples.iter().enumerate() {
        let (oa, ob) = (w.obj_off[i], w.obj_off[i + 1]);
        let src = if q.is_some() { &w.pre } else { &w.emb };
        let pools = zero(&mut w.pools, GROUPS * emb_w);
        let rows = &src[oa * emb_w..ob * emb_w];
        layer::pool(lv, rows, emb_w, &sample.input.groups, pools)?;
        let total = zero(&mut w.total, own_w);
        layer::context(lv, pools, own_w, total)?;
        let bm = &mut w.board_m[i * own_w..(i + 1) * own_w];
        narrow(lv, q, total, c.pool, &mut w.d[0], bm)?;
        let dst = (w.seat_in.as_mut_slice(), w.own_m.as_mut_slice());
        fill_seat_rows(lv, c, pq, (sample, w.seat_off[i]), (pools, &w.d[0]), dst)?;
    }
    Ok(())
}

fn trunk_batch(
    lv: Level,
    c: &Config,
    pq: Pq<'_>,
    samples: &[Sample<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let (p, q) = pq;
    let (hid, trunk_w, m) = (
        p.dims.hid,
        p.dims.trunk_in(),
        *w.seat_off.last().unwrap_or(&0),
    );
    let (sc, out) = ((&mut w.pre, &mut w.qsc), (&mut w.h, &mut w.h_m));
    act_batch(lv, pq, (Layer::Seat, None), (&w.seat_in, m), sc, out)?;
    w.ctx_m.resize(samples.len() * hid, false);
    w.trunk_in.resize(m * trunk_w, 0.0);
    w.d[0].resize(hid, 0.0);
    for (i, sample) in samples.iter().enumerate() {
        let (sa, sb) = (w.seat_off[i], w.seat_off[i + 1]);
        let src = if q.is_some() { &w.pre } else { &w.h };
        let ctx_raw = zero(&mut w.ctx_raw, hid);
        layer::context(lv, &src[sa * hid..sb * hid], hid, ctx_raw)?;
        let cm = &mut w.ctx_m[i * hid..(i + 1) * hid];
        narrow(lv, q, ctx_raw, c.ctx, &mut w.d[0], cm)?;
        for r in 0..sample.input.seats {
            let sr = sa + r;
            put(&mut w.trunk_in, trunk_w, sr, 0, &w.h[sr * hid..][..hid]);
            put(&mut w.trunk_in, trunk_w, sr, hid, &w.d[0]);
        }
    }
    let (sc, out) = ((&mut w.pre, &mut w.qsc), (&mut w.t, &mut w.t_m));
    act_batch(lv, pq, (Layer::Trunk, None), (&w.trunk_in, m), sc, out)?;
    logits_batch(lv, pq, Layer::Value, (&w.t, m), &mut w.qsc, &mut w.logits)?;
    w.shares.resize(m, 0.0);
    w.d_logits.resize(m, 0.0);
    Ok(())
}

fn fill_opt_rows(
    (emb_w, hid, opt_w): Tri,
    sample: &Sample<'_>,
    (oa, sa, ca): Tri,
    (emb, t): (&[f32], &[f32]),
    opt_in: &mut [f32],
) {
    let x = sample.input;
    for j in 0..x.opts {
        let orow = &mut opt_in[(ca + j) * opt_w..][..opt_w];
        let o_src = &x.opt[j * OPTION.len()..][..OPTION.len()];
        expand_u7(o_src, &mut orow[..OPTION.len()]);
        for (slot, &r) in x.refs[j].iter().enumerate() {
            let dst = &mut orow[OPTION.len() + slot * emb_w..][..emb_w];
            if r != NO_OBJ {
                dst.copy_from_slice(&emb[(oa + usize::from(r)) * emb_w..][..emb_w]);
            } else {
                dst.fill(0.0);
            }
        }
        for (slot, &r) in x.opt_seats[j].iter().enumerate() {
            let dst = &mut orow[OPTION.len() + 3 * emb_w + slot * hid..][..hid];
            if r != NO_SEAT {
                dst.copy_from_slice(&t[(sa + usize::from(r)) * hid..][..hid]);
            } else {
                dst.fill(0.0);
            }
        }
    }
}

fn options_batch(lv: Level, pq: Pq<'_>, samples: &[Sample<'_>], w: &mut Work) -> Result<(), Error> {
    let d = pq.0.dims;
    let dims = (d.emb, d.hid, d.opt_in());
    let m = *w.opt_off.last().unwrap_or(&0);
    w.opt_in.resize(m * dims.2, 0.0);
    for (i, sample) in samples.iter().enumerate() {
        let (ca, cb) = (w.opt_off[i], w.opt_off[i + 1]);
        if ca != cb {
            let offs = (w.obj_off[i], w.seat_off[i], ca);
            fill_opt_rows(dims, sample, offs, (&w.emb, &w.t), &mut w.opt_in);
        }
    }
    let tbl = Some((OPTS, samples, w.opt_off.as_slice()));
    let (sc, out) = ((&mut w.pre, &mut w.qsc), (&mut w.oh, &mut w.oh_m));
    act_batch(lv, pq, (Layer::Option, tbl), (&w.opt_in, m), sc, out)?;
    logits_batch(lv, pq, Layer::Policy, (&w.oh, m), &mut w.qsc, &mut w.policy)?;
    w.probs.resize(m, 0.0);
    w.d_policy.resize(m, 0.0);
    Ok(())
}

fn heads_batch(
    lv: Level,
    c: &Config,
    samples: &[Sample<'_>],
    all_opts: bool,
    w: &mut Work,
    mut on_sample_loss: impl FnMut(usize, Loss),
) -> Result<Loss, Error> {
    let mut total = Loss::default();
    for (i, sample) in samples.iter().enumerate() {
        let (sa, sb) = (w.seat_off[i], w.seat_off[i + 1]);
        let (sh, dl) = (&mut w.shares[sa..sb], &mut w.d_logits[sa..sb]);
        let (zl, tv) = (&w.logits[sa..sb], sample.target.value);
        let v = value_head_slice(lv, zl, tv, c.value, sh, dl, &mut w.zeros)?;
        let (ca, cb) = (w.opt_off[i], w.opt_off[i + 1]);
        let p = if all_opts || !sample.target.policy.is_empty() {
            let tgt = (sample.target.policy, sample.target.policy_mask);
            let (pr, dp) = (&mut w.probs[ca..cb], &mut w.d_policy[ca..cb]);
            head_slice(lv, &w.policy[ca..cb], tgt, c.policy, pr, dp, &mut w.zeros)?
        } else {
            0.0
        };
        on_sample_loss(
            i,
            Loss {
                value: v,
                policy: p,
            },
        );
        total.value += v;
        total.policy += p;
    }
    Ok(total)
}

/// Batched forward pass over `samples`, storing all activations and losses.
/// Returns `(total_value_loss, total_policy_loss)` in exact sample order.
pub(super) fn pass_batch(
    lv: Level,
    c: &Config,
    pq: Pq<'_>,
    samples: &[Sample<'_>],
    all_opts: bool,
    w: &mut Work,
    on_sample_loss: impl FnMut(usize, Loss),
) -> Result<Loss, Error> {
    for x in samples {
        finite("value target", x.target.value)?;
        finite("policy target", x.target.policy)?;
    }
    build_offsets(samples, all_opts, w);
    board_batch(lv, c, pq, samples, all_opts, w)?;
    trunk_batch(lv, c, pq, samples, w)?;
    options_batch(lv, pq, samples, w)?;
    heads_batch(lv, c, samples, all_opts, w, on_sample_loss)
}

pub(super) fn scatter_opt_grad(
    lv: Level,
    (emb_w, hid, opt_w): Tri,
    sample: &Sample<'_>,
    (oa, sa, ca): Tri,
    din: &[f32],
    (de, dt): (&mut [f32], &mut [f32]),
) -> Result<(), Error> {
    let x = sample.input;
    for j in 0..x.opts {
        let row = &din[(ca + j) * opt_w..][..opt_w];
        for (slot, &r) in x.refs[j].iter().enumerate() {
            if r != NO_OBJ {
                let dst = &mut de[(oa + usize::from(r)) * emb_w..][..emb_w];
                k::axpy(lv, 1.0, &row[OPTION.len() + slot * emb_w..][..emb_w], dst)?;
            }
        }
        for (slot, &r) in x.opt_seats[j].iter().enumerate() {
            if r != NO_SEAT {
                let dst = &mut dt[(sa + usize::from(r)) * hid..][..hid];
                let src = &row[OPTION.len() + 3 * emb_w + slot * hid..][..hid];
                k::axpy(lv, 1.0, src, dst)?;
            }
        }
    }
    Ok(())
}

fn options_back_batch(
    lv: Level,
    p: &Params,
    samples: &[Sample<'_>],
    w: &mut Work,
    g: &mut Params,
) -> Result<(), Error> {
    let m = *w.opt_off.last().unwrap_or(&0);
    if m == 0 {
        zero_layers(g, &[Layer::Policy, Layer::Option]);
        return Ok(());
    }
    let dims = (p.dims.emb, p.dims.hid, p.dims.opt_in());
    let (hid, opt_w) = (dims.1, dims.2);
    let [doh, dpre, din, _] = &mut w.d;
    doh.resize(m * hid, 0.0);
    let dx = Some((doh.as_mut_slice(), true));
    back_layer(lv, p, Layer::Policy, (&w.oh, &w.d_policy, m), g, dx)?;
    dpre.resize(m * hid, 0.0);
    layer::clamp_back(lv, doh, &w.oh_m, dpre)?;
    din.resize(m * opt_w, 0.0);
    let dx = Some((din.as_mut_slice(), true));
    back_layer(lv, p, Layer::Option, (&w.opt_in, dpre, m), g, dx)?;
    for (i, sample) in samples.iter().enumerate() {
        let (ca, cb) = (w.opt_off[i], w.opt_off[i + 1]);
        if ca == cb {
            continue;
        }
        cards::back(lv, g, OPTS, sample.input, &dpre[ca * hid..cb * hid])?;
        let offs = (w.obj_off[i], w.seat_off[i], ca);
        scatter_opt_grad(lv, dims, sample, offs, din, (&mut w.de, &mut w.dt))?;
    }
    Ok(())
}

/// Propagates trunk input gradients (`w.d[3]`) through context narrow/spread
/// and seat clamp into `w.d[0]` (`dpre` for `Layer::Seat`).
pub(super) fn trunk_ctx_back(
    lv: Level,
    c: &Config,
    p: &Params,
    samples: &[Sample<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let m = *w.seat_off.last().unwrap_or(&0);
    let (hid, trunk_w) = (p.dims.hid, p.dims.trunk_in());
    let [dpre, dh, _, dctx] = &mut w.d;
    dh.resize(m * hid, 0.0);
    let (sum, dctx_raw) = (zero(&mut w.ctx_sum, hid), zero(&mut w.pre, hid));
    for (i, sample) in samples.iter().enumerate() {
        let (sa, sb) = (w.seat_off[i], w.seat_off[i + 1]);
        sum.fill(0.0);
        for r in 0..sample.input.seats {
            let sr = sa + r;
            dh[sr * hid..][..hid].copy_from_slice(&dctx[sr * trunk_w..][..hid]);
            k::axpy(lv, 1.0, &dctx[sr * trunk_w + hid..][..hid], sum)?;
        }
        layer::narrow_back(lv, sum, c.ctx, &w.ctx_m[i * hid..(i + 1) * hid], dctx_raw)?;
        layer::spread(lv, dctx_raw, &mut dh[sa * hid..sb * hid])?;
    }
    layer::clamp_back(lv, dh, &w.h_m, dpre)?;
    Ok(())
}

/// Propagates seat input gradients (`w.d[2]`) through board/own narrows,
/// pooling, and object clamp into `w.pre` (`dpre` for `Layer::Obj`).
pub(super) fn board_pool_back(
    lv: Level,
    c: &Config,
    p: &Params,
    samples: &[Sample<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let d = p.dims;
    let m = *w.obj_off.last().unwrap_or(&0);
    let (emb_w, own_w, seat_w) = (d.emb, PLACES * d.emb, d.seat_in());
    let [tmp, dboard, dseat, dpools] = &mut w.d;
    for (i, sample) in samples.iter().enumerate() {
        let (x, oa, ob, sa) = (sample.input, w.obj_off[i], w.obj_off[i + 1], w.seat_off[i]);
        let (dp, db, tp) = (
            zero(dpools, GROUPS * emb_w),
            zero(dboard, own_w),
            zero(tmp, own_w),
        );
        for r in 0..x.seats {
            let (sr, row) = (sa + r, &dseat[(sa + r) * seat_w..][..seat_w]);
            if let Some(id) = x.ids[r] {
                let om = &w.own_m[sr * own_w..][..own_w];
                layer::narrow_back(lv, &row[OWN..d.game_at()], c.pool, om, tp)?;
                k::axpy(lv, 1.0, tp, &mut dp[id * own_w..][..own_w])?;
            }
            k::axpy(lv, 1.0, &row[d.board()..], db)?;
        }
        let bm = &w.board_m[i * own_w..(i + 1) * own_w];
        layer::narrow_back(lv, db, c.pool, bm, tp)?;
        layer::spread(lv, tp, dp)?;
        let de = &mut w.de[oa * emb_w..ob * emb_w];
        layer::pool_back(lv, dp, emb_w, &x.groups, de)?;
    }
    w.pre.resize(m * emb_w, 0.0);
    layer::clamp_back(lv, &w.de, &w.emb_m, &mut w.pre)?;
    Ok(())
}

fn trunk_back_batch(
    lv: Level,
    c: &Config,
    p: &Params,
    samples: &[Sample<'_>],
    w: &mut Work,
    g: &mut Params,
) -> Result<(), Error> {
    let m = *w.seat_off.last().unwrap_or(&0);
    if m == 0 {
        zero_layers(g, &[Layer::Value, Layer::Trunk, Layer::Seat]);
        return Ok(());
    }
    let (seat_w, hid, trunk_w) = (p.dims.seat_in(), p.dims.hid, p.dims.trunk_in());
    let dx = Some((w.dt.as_mut_slice(), false));
    back_layer(lv, p, Layer::Value, (&w.t, &w.d_logits, m), g, dx)?;
    let [dpre, _, _, dctx] = &mut w.d;
    dpre.resize(m * hid, 0.0);
    layer::clamp_back(lv, &w.dt, &w.t_m, dpre)?;
    dctx.resize(m * trunk_w, 0.0);
    let dx = Some((dctx.as_mut_slice(), true));
    back_layer(lv, p, Layer::Trunk, (&w.trunk_in, dpre, m), g, dx)?;
    trunk_ctx_back(lv, c, p, samples, w)?;
    let [dpre, _, dseat, _] = &mut w.d;
    dseat.resize(m * seat_w, 0.0);
    let dx = Some((dseat.as_mut_slice(), true));
    back_layer(lv, p, Layer::Seat, (&w.seat_in, dpre, m), g, dx)
}

fn board_back_batch(
    lv: Level,
    c: &Config,
    p: &Params,
    samples: &[Sample<'_>],
    w: &mut Work,
    g: &mut Params,
) -> Result<(), Error> {
    let m = *w.obj_off.last().unwrap_or(&0);
    if m == 0 {
        zero_layers(g, &[Layer::Obj]);
        return Ok(());
    }
    board_pool_back(lv, c, p, samples, w)?;
    back_layer(lv, p, Layer::Obj, (&w.feats_f32, &w.pre, m), g, None)?;
    let emb_w = p.dims.emb;
    for (i, sample) in samples.iter().enumerate() {
        let (oa, ob) = (w.obj_off[i], w.obj_off[i + 1]);
        cards::back(lv, g, CARDS, sample.input, &w.pre[oa * emb_w..ob * emb_w])?;
    }
    Ok(())
}

/// Batched forward + backward pass for a shard's `samples`: bit-exact with
/// calling [`super::loss_grad`] / [`super::loss_grad_quant`] on each sample in
/// order. Overwrites `g`'s dense layers and adds into `g`'s card tables
/// (callers must zero touched table rows beforehand).
pub fn loss_grad_batch(
    lv: Level,
    c: &Config,
    pq: Pq<'_>,
    samples: &[Sample<'_>],
    w: &mut Work,
    g: &mut Params,
) -> Result<Loss, Error> {
    if samples.is_empty() {
        return Ok(Loss::default());
    }
    let p_eff = pq.1.map_or(pq.0, |q| &q.deq);
    let loss = pass_batch(lv, c, (p_eff, pq.1), samples, false, w, |_, _| {})?;
    let objs = *w.obj_off.last().unwrap_or(&0);
    let seats = *w.seat_off.last().unwrap_or(&0);
    zero(&mut w.de, objs * p_eff.dims.emb);
    zero(&mut w.dt, seats * p_eff.dims.hid);
    options_back_batch(lv, p_eff, samples, w, g)?;
    trunk_back_batch(lv, c, p_eff, samples, w, g)?;
    board_back_batch(lv, c, p_eff, samples, w, g)?;
    Ok(loss)
}

/// Batched forward-only evaluation over `samples`: invokes `on_sample(idx, loss, policy_logits)`
/// for every sample in order, with stacked clamped activations in `w.clamped()`.
pub fn forward_batch_eval(
    lv: Level,
    c: &Config,
    pq: Pq<'_>,
    samples: &[Sample<'_>],
    w: &mut Work,
    mut on_sample: impl FnMut(usize, Loss, &[f32]),
) -> Result<(), Error> {
    if samples.is_empty() {
        return Ok(());
    }
    let p_eff = pq.1.map_or(pq.0, |q| &q.deq);
    let (mut stack, mut heap) = ([Loss::default(); 32], Vec::new());
    let losses = if samples.len() <= stack.len() {
        &mut stack[..samples.len()]
    } else {
        heap.resize(samples.len(), Loss::default());
        heap.as_mut_slice()
    };
    pass_batch(lv, c, (p_eff, pq.1), samples, true, w, |i, l| losses[i] = l)?;
    for (i, &l) in losses.iter().enumerate() {
        let (ca, cb) = (w.opt_off[i], w.opt_off[i + 1]);
        on_sample(i, l, &w.policy[ca..cb]);
    }
    Ok(())
}
