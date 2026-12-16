//! An `mlp` net's float shadow: the integer net's layers in `f32`, forward
//! and backward, with the value and policy losses, at the widths of its
//! [`Params`], its card tables ([`cards`]) added to the sums they feed.
//!
//! Design: the nets plan's trainer section; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The graph is `gx-infer`'s `mlp` (its module doc), each `requant` a clamp
//! to `0..=1` and each `narrow` a [`layer::narrow`] at the net's shift:
//! objects to embeddings, the 27 pools and the three board pools, each seat
//! row's input (its features, its own pools, the game, the board), the seat
//! layer, the context, the trunk and a value logit a seat row, softmax to
//! shares; each option row's input (its features, its objects' embeddings,
//! the trunk outputs of the seat it names and of the viewer), the option
//! layer and a policy logit. The losses are softmax cross-entropy of the
//! shares against the value target and of the option logits against the
//! policy target (visit shares), each times its weight in [`Config`].

mod batched;
mod loss;
mod super_batch;

pub use batched::{forward_batch_eval, loss_grad_batch};
pub use super_batch::{ShardOut, loss_grad_super_batch};

use crate::cards::{self, CARDS, OPTS};
use crate::input::{Input, NO_OBJ, NO_SEAT, expand_u7};
use crate::layer::{self, Shape};
use crate::param::{Layer, Params};
use crate::quant::{self, QScratch, Quant};
use crate::{Error, finite};
use gx_infer::mlp::front::{GAME, GROUPS, OPTION, PLACES, SEAT};
use gx_infer::mlp::{OBJ, OWN};
use gx_simd::Level;
use gx_simd::f32 as k;
use loss::{head, value_head};

/// The net's fixed shifts and the losses' weights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// `narrow` of a pool's sums.
    pub pool: u8,
    /// `narrow` of the context's sums.
    pub ctx: u8,
    /// The value loss's weight.
    pub value: f32,
    /// The policy loss's weight.
    pub policy: f32,
    /// Train through the integer net's forward pass ([`quant`]): the
    /// weights rounded each step, gradients straight through.
    pub quant: bool,
}

impl Default for Config {
    /// Pool shift 3, context shift 2 (four full seat rows fill it), both
    /// losses at weight 1, the float forward pass.
    fn default() -> Config {
        Config {
            pool: 3,
            ctx: 2,
            value: 1.0,
            policy: 1.0,
            quant: false,
        }
    }
}

/// What a sample is trained toward; an empty slice trains no head.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target<'a> {
    /// Each seat row's share (non-negative, sum `<= 1`; any remainder `1 - sum`
    /// applies the no-winner Brier penalty `sum p^2`).
    pub value: &'a [f32],
    /// Each option's share of the visits (non-negative, summing to 1).
    pub policy: &'a [f32],
    /// Candidate rows the policy softmax runs over; empty uses all rows.
    pub policy_mask: &'a [bool],
}

/// A sample's losses, each times its weight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loss {
    /// The value loss.
    pub value: f32,
    /// The policy loss.
    pub policy: f32,
}

impl Loss {
    /// The sum the gradient is of.
    pub fn total(&self) -> f32 {
        self.value + self.policy
    }
}

/// One sample's activations, masks and gradients, reused between samples.
#[derive(Clone, Debug, Default)]
pub struct Work {
    feats_f32: Vec<f32>,
    pre: Vec<f32>,
    emb: Vec<f32>,
    emb_m: Vec<bool>,
    pools: Vec<f32>,
    total: Vec<f32>,
    board_m: Vec<bool>,
    own_m: Vec<bool>,
    seat_in: Vec<f32>,
    h: Vec<f32>,
    h_m: Vec<bool>,
    ctx_raw: Vec<f32>,
    ctx_m: Vec<bool>,
    trunk_in: Vec<f32>,
    t: Vec<f32>,
    t_m: Vec<bool>,
    logits: Vec<f32>,
    /// Out: each seat row's share.
    pub shares: Vec<f32>,
    opt_in: Vec<f32>,
    oh: Vec<f32>,
    oh_m: Vec<bool>,
    /// Out: each option's logit.
    pub policy: Vec<f32>,
    probs: Vec<f32>,
    d_logits: Vec<f32>,
    d_policy: Vec<f32>,
    d: [Vec<f32>; 4],
    qsc: QScratch,
    de: Vec<f32>,
    dt: Vec<f32>,
    zeros: Vec<f32>,
    ctx_sum: Vec<f32>,
    obj_off: Vec<usize>,
    seat_off: Vec<usize>,
    opt_off: Vec<usize>,
}

impl Work {
    /// Clamped-layer outputs from the last forward pass, in layer order:
    /// `[Obj, Seat, Trunk, Option]`.
    pub fn clamped(&self) -> [&[f32]; 4] {
        [&self.emb, &self.h, &self.t, &self.oh]
    }
}

fn zero<T: Copy + Default>(v: &mut Vec<T>, n: usize) -> &mut [T] {
    v.clear();
    v.resize(n, T::default());
    v
}

/// Copies `src` to row `r` of `dst`'s rows of `w` from `at`.
fn put(dst: &mut [f32], w: usize, r: usize, at: usize, src: &[f32]) {
    dst[r * w + at..][..src.len()].copy_from_slice(src);
}

/// Dense layer `l`, the rows of the card table that feeds it (`t`: which, and
/// the sample), then its clamp to `0..=1`: in `f32`, or the integer net's own
/// (`q`).
fn act(
    lv: Level,
    (p, q): (&Params, Option<&Quant>),
    (l, t): (Layer, Option<(usize, &Input)>),
    x: &[f32],
    s: Shape,
    (pre, qsc): (&mut Vec<f32>, &mut QScratch),
    (y, mask): (&mut [f32], &mut [bool]),
) -> Result<(), Error> {
    if let Some(q) = q {
        return q.act_with(lv, (l, t), x, s.m, (y, mask), qsc);
    }
    let (w, b) = p.layer(l);
    layer::dense(lv, w, b, x, s, zero(pre, s.m * s.n))?;
    if let Some((t, input)) = t {
        cards::add(lv, p, t, input, pre)?;
    }
    layer::clamp(lv, pre, 1.0, y, mask)?;
    Ok(())
}

/// Logit layer `l`: in `f32`, or the integer net's sums in natural log
/// units (`q`).
fn logits(
    lv: Level,
    (p, q): (&Params, Option<&Quant>),
    l: Layer,
    x: &[f32],
    m: usize,
    qsc: &mut QScratch,
    z: &mut Vec<f32>,
) -> Result<(), Error> {
    let z = zero(z, m);
    if let Some(q) = q {
        return q.logits_with(lv, l, x, m, z, qsc);
    }
    let (w, b) = p.layer(l);
    let k = p.dims.hid;
    layer::dense(lv, w, b, x, Shape { m, k, n: 1 }, z)?;
    Ok(())
}

/// `narrow` of sums `x`: in `f32`, or of exact integer sums (`q`).
fn narrow(
    lv: Level,
    q: Option<&Quant>,
    x: &[f32],
    shift: u8,
    y: &mut [f32],
    mask: &mut [bool],
) -> Result<(), Error> {
    if q.is_some() {
        quant::narrow(x, shift, y, mask);
        return Ok(());
    }
    Ok(layer::narrow(lv, x, shift, y, mask)?)
}

/// What a pool or the context sums: `x`, or under `q` its integers (in
/// `buf`), whose sums are exact.
fn summed<'a>(lv: Level, q: Option<&Quant>, x: &'a [f32], buf: &'a mut Vec<f32>) -> &'a [f32] {
    if q.is_none() {
        return x;
    }
    quant::ints_at(lv, x, buf);
    buf
}

/// The board stage: embeddings, pools and every seat row's input.
fn board(
    lv: Level,
    c: &Config,
    (p, q): (&Params, Option<&Quant>),
    x: &Input,
    w: &mut Work,
) -> Result<(), Error> {
    let d = p.dims;
    let (emb_w, own_w, seat_w) = (d.emb, PLACES * d.emb, d.seat_in());
    let s = Shape {
        m: x.objs,
        k: OBJ,
        n: emb_w,
    };
    let n = x.objs * emb_w;
    w.feats_f32.resize(x.feats.len(), 0.0);
    k::expand_u7(lv, &x.feats, &mut w.feats_f32)?;
    let (emb, emb_m) = (zero(&mut w.emb, n), zero(&mut w.emb_m, n));
    act(
        lv,
        (p, q),
        (Layer::Obj, Some((CARDS, x))),
        &w.feats_f32,
        s,
        (&mut w.pre, &mut w.qsc),
        (emb, emb_m),
    )?;
    let src = summed(lv, q, &w.emb, &mut w.pre);
    layer::pool(
        lv,
        src,
        emb_w,
        &x.groups,
        zero(&mut w.pools, GROUPS * emb_w),
    )?;
    layer::context(lv, &w.pools, own_w, zero(&mut w.total, own_w))?;
    let board = zero(&mut w.pre, own_w);
    narrow(lv, q, &w.total, c.pool, board, zero(&mut w.board_m, own_w))?;
    let m = x.seats;
    let seat_in = zero(&mut w.seat_in, m * seat_w);
    let own_m = zero(&mut w.own_m, m * own_w);
    let mut game_f = [0.0f32; GAME.len()];
    expand_u7(&x.game, &mut game_f);
    for r in 0..m {
        expand_u7(
            &x.seat[r * SEAT.len()..][..SEAT.len()],
            &mut seat_in[r * seat_w..][..SEAT.len()],
        );
        if let Some(id) = x.ids[r] {
            let row = &mut seat_in[r * seat_w..][OWN..d.game_at()];
            let pools = &w.pools[id * own_w..][..own_w];
            narrow(lv, q, pools, c.pool, row, &mut own_m[r * own_w..][..own_w])?;
        }
        put(seat_in, seat_w, r, d.game_at(), &game_f);
        put(seat_in, seat_w, r, d.board(), &w.pre[..own_w]);
    }
    Ok(())
}

/// The seat layer, the context, the trunk and the value logits.
fn trunk(
    lv: Level,
    c: &Config,
    (p, q): (&Params, Option<&Quant>),
    m: usize,
    w: &mut Work,
) -> Result<(), Error> {
    let (hid, seat_w, trunk_w) = (p.dims.hid, p.dims.seat_in(), p.dims.trunk_in());
    let s = Shape {
        m,
        k: seat_w,
        n: hid,
    };
    let (h, h_m) = (zero(&mut w.h, m * hid), zero(&mut w.h_m, m * hid));
    act(
        lv,
        (p, q),
        (Layer::Seat, None),
        &w.seat_in,
        s,
        (&mut w.pre, &mut w.qsc),
        (h, h_m),
    )?;
    let src = summed(lv, q, &w.h, &mut w.pre);
    layer::context(lv, src, hid, zero(&mut w.ctx_raw, hid))?;
    let ctx = zero(&mut w.pre, hid);
    narrow(lv, q, &w.ctx_raw, c.ctx, ctx, zero(&mut w.ctx_m, hid))?;
    let trunk_in = zero(&mut w.trunk_in, m * trunk_w);
    for r in 0..m {
        put(trunk_in, trunk_w, r, 0, &w.h[r * hid..][..hid]);
        put(trunk_in, trunk_w, r, hid, &w.pre[..hid]);
    }
    let s = Shape {
        m,
        k: trunk_w,
        n: hid,
    };
    let (t, t_m) = (zero(&mut w.t, m * hid), zero(&mut w.t_m, m * hid));
    act(
        lv,
        (p, q),
        (Layer::Trunk, None),
        &w.trunk_in,
        s,
        (&mut w.pre, &mut w.qsc),
        (t, t_m),
    )?;
    logits(lv, (p, q), Layer::Value, &w.t, m, &mut w.qsc, &mut w.logits)
}

/// Each option row's input, the option layer and the policy logits.
fn options(
    lv: Level,
    (p, q): (&Params, Option<&Quant>),
    x: &Input,
    w: &mut Work,
) -> Result<(), Error> {
    let (emb_w, hid, opt_w) = (p.dims.emb, p.dims.hid, p.dims.opt_in());
    let n = x.opts;
    let opt_in = zero(&mut w.opt_in, n * opt_w);
    for j in 0..n {
        expand_u7(
            &x.opt[j * OPTION.len()..][..OPTION.len()],
            &mut opt_in[j * opt_w..][..OPTION.len()],
        );
        for (i, &r) in x.refs[j].iter().enumerate() {
            if r != NO_OBJ {
                let r = usize::from(r);
                put(
                    opt_in,
                    opt_w,
                    j,
                    OPTION.len() + i * emb_w,
                    &w.emb[r * emb_w..][..emb_w],
                );
            }
        }
        for (i, &r) in x.opt_seats[j].iter().enumerate() {
            if r != NO_SEAT {
                let r = usize::from(r);
                put(
                    opt_in,
                    opt_w,
                    j,
                    OPTION.len() + 3 * emb_w + i * hid,
                    &w.t[r * hid..][..hid],
                );
            }
        }
    }
    let s = Shape {
        m: n,
        k: opt_w,
        n: hid,
    };
    let (oh, oh_m) = (zero(&mut w.oh, n * hid), zero(&mut w.oh_m, n * hid));
    act(
        lv,
        (p, q),
        (Layer::Option, Some((OPTS, x))),
        &w.opt_in,
        s,
        (&mut w.pre, &mut w.qsc),
        (oh, oh_m),
    )?;
    logits(
        lv,
        (p, q),
        Layer::Policy,
        &w.oh,
        n,
        &mut w.qsc,
        &mut w.policy,
    )
}

/// The forward pass of `x` under `p`, and its losses against `t`: the seat
/// rows' shares in `w.shares`, the option logits in `w.policy`. Refuses a
/// target that is not finite or not its head's length.
pub fn forward(
    lv: Level,
    c: &Config,
    p: &Params,
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
) -> Result<Loss, Error> {
    pass(lv, c, (p, None), x, t, w, true)
}

/// [`forward`] through the integer net's arithmetic: every activation and
/// logit sum `q`'s integer layers' own ([`quant`]).
pub fn forward_quant(
    lv: Level,
    c: &Config,
    q: &Quant,
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
) -> Result<Loss, Error> {
    pass(lv, c, (&q.deq, Some(q)), x, t, w, true)
}

/// [`forward_quant`]'s value loss alone: no option row is run.
pub fn value_loss_quant(
    lv: Level,
    c: &Config,
    q: &Quant,
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
) -> Result<f32, Error> {
    Ok(pass(lv, c, (&q.deq, Some(q)), x, t, w, false)?.value)
}

/// The forward pass under the float weights or `q`; without `policy`, the
/// option rows are not run and their loss is 0.
fn pass(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
    policy: bool,
) -> Result<Loss, Error> {
    finite("value target", t.value)?;
    finite("policy target", t.policy)?;
    board(lv, c, pq, x, w)?;
    trunk(lv, c, pq, x.seats, w)?;
    let value = value_head(
        lv,
        &w.logits,
        t.value,
        c.value,
        &mut w.shares,
        &mut w.d_logits,
        &mut w.zeros,
    )?;
    if !policy {
        return Ok(Loss { value, policy: 0.0 });
    }
    options(lv, pq, x, w)?;
    let policy = head(
        lv,
        &w.policy,
        (t.policy, t.policy_mask),
        c.policy,
        &mut w.probs,
        &mut w.d_policy,
        &mut w.zeros,
    )?;
    Ok(Loss { value, policy })
}

/// The policy head's backward pass: the option and policy layers' gradients,
/// and the option inputs' gradient spread to the embeddings (`de`) and the
/// trunk outputs (`dt`).
fn options_back(
    lv: Level,
    p: &Params,
    x: &Input,
    w: &mut Work,
    g: &mut Params,
    de: &mut [f32],
    dt: &mut [f32],
) -> Result<(), Error> {
    let (emb_w, hid, opt_w) = (p.dims.emb, p.dims.hid, p.dims.opt_in());
    let n = x.opts;
    let [doh, dpre, din, _] = &mut w.d;
    let (pw, _) = p.layer(Layer::Policy);
    let s = Shape { m: n, k: hid, n: 1 };
    layer::dense_back(
        lv,
        pw,
        &w.oh,
        &w.d_policy,
        s,
        g.layer_mut(Layer::Policy),
        Some(zero(doh, n * hid)),
    )?;
    layer::clamp_back(lv, doh, &w.oh_m, zero(dpre, n * hid))?;
    let (ow, _) = p.layer(Layer::Option);
    let s = Shape {
        m: n,
        k: opt_w,
        n: hid,
    };
    layer::dense_back(
        lv,
        ow,
        &w.opt_in,
        dpre,
        s,
        g.layer_mut(Layer::Option),
        Some(zero(din, n * opt_w)),
    )?;
    cards::back(lv, g, OPTS, x, dpre)?;
    for j in 0..n {
        let row = &din[j * opt_w..][..opt_w];
        for (i, &r) in x.refs[j].iter().enumerate() {
            if r != NO_OBJ {
                let r = usize::from(r);
                k::axpy(
                    lv,
                    1.0,
                    &row[OPTION.len() + i * emb_w..][..emb_w],
                    &mut de[r * emb_w..][..emb_w],
                )?;
            }
        }
        for (i, &r) in x.opt_seats[j].iter().enumerate() {
            if r != NO_SEAT {
                let r = usize::from(r);
                let src = &row[OPTION.len() + 3 * emb_w + i * hid..][..hid];
                k::axpy(lv, 1.0, src, &mut dt[r * hid..][..hid])?;
            }
        }
    }
    Ok(())
}

/// The trunk's backward pass from the trunk outputs' gradient `dt`: the
/// value, trunk and seat layers' gradients, and the seat inputs' gradient
/// into `w.d[2]`.
fn trunk_back(
    lv: Level,
    c: &Config,
    p: &Params,
    m: usize,
    w: &mut Work,
    g: &mut Params,
    dt: &mut [f32],
) -> Result<(), Error> {
    let (hid, seat_w, trunk_w) = (p.dims.hid, p.dims.seat_in(), p.dims.trunk_in());
    let (vw, _) = p.layer(Layer::Value);
    let s = Shape { m, k: hid, n: 1 };
    layer::dense_back(
        lv,
        vw,
        &w.t,
        &w.d_logits,
        s,
        g.layer_mut(Layer::Value),
        Some(&mut *dt),
    )?;
    let [dpre, dh, dseat, dctx] = &mut w.d;
    layer::clamp_back(lv, dt, &w.t_m, zero(dpre, m * hid))?;
    let (tw, _) = p.layer(Layer::Trunk);
    let dtrunk = zero(dctx, m * trunk_w);
    let s = Shape {
        m,
        k: trunk_w,
        n: hid,
    };
    layer::dense_back(
        lv,
        tw,
        &w.trunk_in,
        dpre,
        s,
        g.layer_mut(Layer::Trunk),
        Some(&mut *dtrunk),
    )?;
    let dh = zero(dh, m * hid);
    let mut sum = vec![0.0; hid];
    for r in 0..m {
        dh[r * hid..][..hid].copy_from_slice(&dtrunk[r * trunk_w..][..hid]);
        k::axpy(lv, 1.0, &dtrunk[r * trunk_w + hid..][..hid], &mut sum)?;
    }
    let dctx_raw = zero(dctx, hid);
    layer::narrow_back(lv, &sum, c.ctx, &w.ctx_m, dctx_raw)?;
    layer::spread(lv, dctx_raw, dh)?;
    layer::clamp_back(lv, dh, &w.h_m, zero(dpre, m * hid))?;
    let (sw, _) = p.layer(Layer::Seat);
    let s = Shape {
        m,
        k: seat_w,
        n: hid,
    };
    layer::dense_back(
        lv,
        sw,
        &w.seat_in,
        dpre,
        s,
        g.layer_mut(Layer::Seat),
        Some(zero(dseat, m * seat_w)),
    )?;
    Ok(())
}

/// The board's backward pass from the seat inputs' gradient (`w.d[2]`) and
/// the embeddings' gradient so far (`de`): the object layer's gradients.
fn board_back(
    lv: Level,
    c: &Config,
    p: &Params,
    x: &Input,
    w: &mut Work,
    g: &mut Params,
    de: &mut [f32],
) -> Result<(), Error> {
    let d = p.dims;
    let (emb_w, own_w, seat_w) = (d.emb, PLACES * d.emb, d.seat_in());
    let [tmp, dboard, dseat, dpools] = &mut w.d;
    let dpools = zero(dpools, GROUPS * emb_w);
    let dboard = zero(dboard, own_w);
    let tmp = zero(tmp, own_w);
    for r in 0..x.seats {
        let row = &dseat[r * seat_w..][..seat_w];
        if let Some(id) = x.ids[r] {
            layer::narrow_back(
                lv,
                &row[OWN..d.game_at()],
                c.pool,
                &w.own_m[r * own_w..][..own_w],
                tmp,
            )?;
            k::axpy(lv, 1.0, tmp, &mut dpools[id * own_w..][..own_w])?;
        }
        k::axpy(lv, 1.0, &row[d.board()..], dboard)?;
    }
    layer::narrow_back(lv, dboard, c.pool, &w.board_m, tmp)?;
    layer::spread(lv, tmp, dpools)?;
    layer::pool_back(lv, dpools, emb_w, &x.groups, de)?;
    let n = x.objs * emb_w;
    layer::clamp_back(lv, de, &w.emb_m, zero(&mut w.pre, n))?;
    let (ow, _) = p.layer(Layer::Obj);
    let s = Shape {
        m: x.objs,
        k: OBJ,
        n: emb_w,
    };
    layer::dense_back(
        lv,
        ow,
        &w.feats_f32,
        &w.pre,
        s,
        g.layer_mut(Layer::Obj),
        None,
    )?;
    cards::back(lv, g, CARDS, x, &w.pre)
}

/// The forward pass and its losses ([`forward`]), then the backward pass:
/// the gradient of [`Loss::total`] is **added** to `g`.
pub fn loss_grad(
    lv: Level,
    c: &Config,
    p: &Params,
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
    g: &mut Params,
) -> Result<Loss, Error> {
    grad_of(lv, c, (p, None), x, t, w, g)
}

/// [`loss_grad`] through `q`'s forward pass ([`forward_quant`]), the
/// gradient straight through: the backward pass multiplies by the
/// dequantised weights, and `g` is the float weights' gradient.
pub fn loss_grad_quant(
    lv: Level,
    c: &Config,
    q: &Quant,
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
    g: &mut Params,
) -> Result<Loss, Error> {
    grad_of(lv, c, (&q.deq, Some(q)), x, t, w, g)
}

/// The forward and backward passes under the float weights or `q`.
fn grad_of(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
    g: &mut Params,
) -> Result<Loss, Error> {
    // A sample with no policy target has no policy gradient.
    let policy = !t.policy.is_empty();
    let loss = pass(lv, c, pq, x, t, w, policy)?;
    let p = pq.0;
    let mut de = vec![0.0; x.objs * p.dims.emb];
    let mut dt = vec![0.0; x.seats * p.dims.hid];
    if policy {
        options_back(lv, p, x, w, g, &mut de, &mut dt)?;
    }
    trunk_back(lv, c, p, x.seats, w, g, &mut dt)?;
    board_back(lv, c, p, x, w, g, &mut de)?;
    Ok(loss)
}
