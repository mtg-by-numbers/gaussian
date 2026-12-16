//! Super-batched shard forward and backward passes: stacks `G` shards at once
//! through every row-independent forward GEMM and backward input-gradient GEMM
//! (`dx = dy * W`), amortising weight-matrix L2 streaming `G`x, while writing
//! each shard's parameter gradient (`dw = dy^T * X`, `db = sum_rows(dy)`)
//! independently so every shard matches [`super::loss_grad_batch`] bit for bit.

use super::batched::{board_pool_back, pass_batch, scatter_opt_grad, trunk_ctx_back, zero_layers};
use super::{Config, Loss, Work, zero};
use crate::Error;
use crate::batch::Sample;
use crate::cards::{self, CARDS, OPTS};
use crate::layer::{self, Shape};
use crate::param::{Layer, Params};
use crate::quant::Quant;
use gx_infer::mlp::OBJ;
use gx_simd::Level;

/// Per-shard output target inside [`loss_grad_super_batch`].
pub struct ShardOut<'a> {
    /// Start index (inclusive) of this shard's slice within `samples`.
    pub samples_start: usize,
    /// End index (exclusive) of this shard's slice within `samples`.
    pub samples_end: usize,
    /// Per-shard gradient buffer (dense layers overwritten; card tables added into).
    pub g: &'a mut Params,
    /// Out: summed value and policy losses across this shard's samples.
    pub loss: Loss,
}

fn dx_layer(
    lv: Level,
    p: &Params,
    l: Layer,
    (dy, m): (&[f32], usize),
    dx: &mut [f32],
    set: bool,
) -> Result<(), Error> {
    let (k, n) = p.dims.dense()[l as usize];
    let (wl, _) = p.layer(l);
    layer::dense_dx(lv, wl, dy, Shape { m, k, n }, dx, set)?;
    Ok(())
}

fn grad_layer(
    lv: Level,
    p: &Params,
    l: Layer,
    (x, dy, m): (&[f32], &[f32], usize),
    g: &mut Params,
) -> Result<(), Error> {
    let (k, n) = p.dims.dense()[l as usize];
    layer::dense_grad_set(lv, x, dy, Shape { m, k, n }, g.layer_mut(l))?;
    Ok(())
}

fn zero_all_shards(shards: &mut [ShardOut<'_>], layers: &[Layer]) {
    for sh in shards {
        zero_layers(sh.g, layers);
    }
}

fn options_shard_grads(
    lv: Level,
    p: &Params,
    samples: &[Sample<'_>],
    shards: &mut [ShardOut<'_>],
    dpre: &[f32],
    w: &Work,
) -> Result<(), Error> {
    let (hid, opt_w) = (p.dims.hid, p.dims.opt_in());
    for sh in shards {
        let (ca, cb) = (w.opt_off[sh.samples_start], w.opt_off[sh.samples_end]);
        let m_opt = cb - ca;
        if m_opt == 0 {
            zero_layers(sh.g, &[Layer::Policy, Layer::Option]);
            continue;
        }
        let pol = (&w.oh[ca * hid..cb * hid], &w.d_policy[ca..cb], m_opt);
        grad_layer(lv, p, Layer::Policy, pol, sh.g)?;
        let opt = (
            &w.opt_in[ca * opt_w..cb * opt_w],
            &dpre[ca * hid..cb * hid],
            m_opt,
        );
        grad_layer(lv, p, Layer::Option, opt, sh.g)?;
        for (i, sample) in samples[sh.samples_start..sh.samples_end].iter().enumerate() {
            let gi = sh.samples_start + i;
            let (sa, sb) = (w.opt_off[gi], w.opt_off[gi + 1]);
            if sa < sb {
                cards::back(lv, sh.g, OPTS, sample.input, &dpre[sa * hid..sb * hid])?;
            }
        }
    }
    Ok(())
}

fn options_back_super(
    lv: Level,
    p: &Params,
    samples: &[Sample<'_>],
    shards: &mut [ShardOut<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let m = *w.opt_off.last().unwrap_or(&0);
    if m == 0 {
        zero_all_shards(shards, &[Layer::Policy, Layer::Option]);
        return Ok(());
    }
    let dims = (p.dims.emb, p.dims.hid, p.dims.opt_in());
    let (hid, opt_w) = (dims.1, dims.2);
    let [doh, dpre, din, _] = &mut w.d;
    doh.resize(m * hid, 0.0);
    dx_layer(lv, p, Layer::Policy, (&w.d_policy, m), doh, true)?;
    dpre.resize(m * hid, 0.0);
    layer::clamp_back(lv, doh, &w.oh_m, dpre)?;
    din.resize(m * opt_w, 0.0);
    dx_layer(lv, p, Layer::Option, (dpre, m), din, true)?;
    let dpre_ref = w.d[1].as_slice();
    options_shard_grads(lv, p, samples, shards, dpre_ref, w)?;
    let din_ref = w.d[2].as_slice();
    for (i, sample) in samples.iter().enumerate() {
        let (ca, cb) = (w.opt_off[i], w.opt_off[i + 1]);
        if ca != cb {
            let offs = (w.obj_off[i], w.seat_off[i], ca);
            scatter_opt_grad(lv, dims, sample, offs, din_ref, (&mut w.de, &mut w.dt))?;
        }
    }
    Ok(())
}

fn trunk_shard_grads(
    lv: Level,
    p: &Params,
    shards: &mut [ShardOut<'_>],
    dpre: &[f32],
    w: &Work,
) -> Result<(), Error> {
    let (hid, trunk_w) = (p.dims.hid, p.dims.trunk_in());
    for sh in shards {
        let (sa, sb) = (w.seat_off[sh.samples_start], w.seat_off[sh.samples_end]);
        let m_seat = sb - sa;
        if m_seat == 0 {
            zero_layers(sh.g, &[Layer::Value, Layer::Trunk]);
            continue;
        }
        let val = (&w.t[sa * hid..sb * hid], &w.d_logits[sa..sb], m_seat);
        grad_layer(lv, p, Layer::Value, val, sh.g)?;
        let trk = (
            &w.trunk_in[sa * trunk_w..sb * trunk_w],
            &dpre[sa * hid..sb * hid],
            m_seat,
        );
        grad_layer(lv, p, Layer::Trunk, trk, sh.g)?;
    }
    Ok(())
}

fn trunk_back_super(
    lv: Level,
    c: &Config,
    p: &Params,
    samples: &[Sample<'_>],
    shards: &mut [ShardOut<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let m = *w.seat_off.last().unwrap_or(&0);
    if m == 0 {
        zero_all_shards(shards, &[Layer::Value, Layer::Trunk, Layer::Seat]);
        return Ok(());
    }
    let (seat_w, hid, trunk_w) = (p.dims.seat_in(), p.dims.hid, p.dims.trunk_in());
    dx_layer(lv, p, Layer::Value, (&w.d_logits, m), &mut w.dt, false)?;
    let [dpre, _, _, dctx] = &mut w.d;
    dpre.resize(m * hid, 0.0);
    layer::clamp_back(lv, &w.dt, &w.t_m, dpre)?;
    dctx.resize(m * trunk_w, 0.0);
    dx_layer(lv, p, Layer::Trunk, (dpre, m), dctx, true)?;
    trunk_shard_grads(lv, p, shards, &w.d[0], w)?;
    trunk_ctx_back(lv, c, p, samples, w)?;
    let [dpre, _, dseat, _] = &mut w.d;
    dseat.resize(m * seat_w, 0.0);
    dx_layer(lv, p, Layer::Seat, (dpre, m), dseat, true)?;
    let dpre_ref = w.d[0].as_slice();
    for sh in shards {
        let (sa, sb) = (w.seat_off[sh.samples_start], w.seat_off[sh.samples_end]);
        let m_seat = sb - sa;
        if m_seat == 0 {
            zero_layers(sh.g, &[Layer::Seat]);
        } else {
            let st = (
                &w.seat_in[sa * seat_w..sb * seat_w],
                &dpre_ref[sa * hid..sb * hid],
                m_seat,
            );
            grad_layer(lv, p, Layer::Seat, st, sh.g)?;
        }
    }
    Ok(())
}

fn board_back_super(
    lv: Level,
    c: &Config,
    p: &Params,
    samples: &[Sample<'_>],
    shards: &mut [ShardOut<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    let m = *w.obj_off.last().unwrap_or(&0);
    if m == 0 {
        zero_all_shards(shards, &[Layer::Obj]);
        return Ok(());
    }
    board_pool_back(lv, c, p, samples, w)?;
    let emb_w = p.dims.emb;
    for sh in shards {
        let (oa, ob) = (w.obj_off[sh.samples_start], w.obj_off[sh.samples_end]);
        let m_obj = ob - oa;
        if m_obj == 0 {
            zero_layers(sh.g, &[Layer::Obj]);
            continue;
        }
        let obj = (
            &w.feats_f32[oa * OBJ..ob * OBJ],
            &w.pre[oa * emb_w..ob * emb_w],
            m_obj,
        );
        grad_layer(lv, p, Layer::Obj, obj, sh.g)?;
        for (i, sample) in samples[sh.samples_start..sh.samples_end].iter().enumerate() {
            let gi = sh.samples_start + i;
            let (sa, sb) = (w.obj_off[gi], w.obj_off[gi + 1]);
            cards::back(
                lv,
                sh.g,
                CARDS,
                sample.input,
                &w.pre[sa * emb_w..sb * emb_w],
            )?;
        }
    }
    Ok(())
}

/// Runs forward + backward across all `samples` belonging to `shards` (contiguous
/// sub-slices `samples[s.samples_start..s.samples_end]`), writing each shard's
/// bit-exact gradient into `s.g` and loss into `s.loss`. Overwrites each shard's
/// dense layers and adds into its card tables (callers must zero touched table rows).
pub fn loss_grad_super_batch(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    samples: &[Sample<'_>],
    shards: &mut [ShardOut<'_>],
    w: &mut Work,
) -> Result<(), Error> {
    if shards.is_empty() {
        return Ok(());
    }
    for sh in shards.iter_mut() {
        sh.loss = Loss::default();
    }
    if samples.is_empty() {
        let all = [
            Layer::Obj,
            Layer::Seat,
            Layer::Trunk,
            Layer::Value,
            Layer::Option,
            Layer::Policy,
        ];
        zero_all_shards(shards, &all);
        return Ok(());
    }
    let p_eff = pq.1.map_or(pq.0, |q| &q.deq);
    let mut cur_sh = 0usize;
    pass_batch(lv, c, (p_eff, pq.1), samples, false, w, |i, l| {
        while cur_sh < shards.len() && i >= shards[cur_sh].samples_end {
            cur_sh += 1;
        }
        if cur_sh < shards.len() {
            shards[cur_sh].loss.value += l.value;
            shards[cur_sh].loss.policy += l.policy;
        }
    })?;
    let objs = *w.obj_off.last().unwrap_or(&0);
    let seats = *w.seat_off.last().unwrap_or(&0);
    zero(&mut w.de, objs * p_eff.dims.emb);
    zero(&mut w.dt, seats * p_eff.dims.hid);
    options_back_super(lv, p_eff, samples, shards, w)?;
    trunk_back_super(lv, c, p_eff, samples, shards, w)?;
    board_back_super(lv, c, p_eff, samples, shards, w)?;
    Ok(())
}
