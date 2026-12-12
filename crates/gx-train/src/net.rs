//! `mlp/1`'s float shadow: the integer net's layers in `f32`, forward and
//! backward, with the value and policy losses.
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

use crate::input::{Input, NO_OBJ, NO_SEAT, expand_u7};
use crate::layer::{self, Shape};
use crate::param::{Layer, Params};
use crate::quant::{self, QScratch, Quant};
use crate::{Error, finite};
use gx_infer::mlp::front::{GAME, GROUPS, OPTION, PLACES, SEAT};
use gx_infer::mlp::model::{HID, OPT_IN, TRUNK_IN};
use gx_infer::mlp::{BOARD, EMB, GAME_AT, OBJ, OWN, SEAT_IN};
use gx_simd::Level;
use gx_simd::f32 as k;

/// A seat's pools: three place groups of an embedding.
const OWN_W: usize = PLACES * EMB;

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

/// Dense layer `l` then its clamp to `0..=1`: in `f32`, or the integer
/// net's own (`q`).
fn act(
    lv: Level,
    (p, q): (&Params, Option<&Quant>),
    l: Layer,
    x: &[f32],
    s: Shape,
    (pre, qsc): (&mut Vec<f32>, &mut QScratch),
    (y, mask): (&mut [f32], &mut [bool]),
) -> Result<(), Error> {
    if let Some(q) = q {
        return q.act_with(lv, l, x, s.m, (y, mask), qsc);
    }
    let (w, b) = p.layer(l);
    layer::dense(lv, w, b, x, s, zero(pre, s.m * s.n))?;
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
    layer::dense(lv, w, b, x, Shape { m, k: HID, n: 1 }, z)?;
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
fn summed<'a>(q: Option<&Quant>, x: &'a [f32], buf: &'a mut Vec<f32>) -> &'a [f32] {
    if q.is_none() {
        return x;
    }
    quant::ints(x, buf);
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
    let s = Shape {
        m: x.objs,
        k: OBJ,
        n: EMB,
    };
    let n = x.objs * EMB;
    w.feats_f32.resize(x.feats.len(), 0.0);
    expand_u7(&x.feats, &mut w.feats_f32);
    let (emb, emb_m) = (zero(&mut w.emb, n), zero(&mut w.emb_m, n));
    act(
        lv,
        (p, q),
        Layer::Obj,
        &w.feats_f32,
        s,
        (&mut w.pre, &mut w.qsc),
        (emb, emb_m),
    )?;
    let src = summed(q, &w.emb, &mut w.pre);
    layer::pool(lv, src, EMB, &x.groups, zero(&mut w.pools, GROUPS * EMB))?;
    layer::context(lv, &w.pools, OWN_W, zero(&mut w.total, OWN_W))?;
    let board = zero(&mut w.pre, OWN_W);
    narrow(lv, q, &w.total, c.pool, board, zero(&mut w.board_m, OWN_W))?;
    let m = x.seats;
    let seat_in = zero(&mut w.seat_in, m * SEAT_IN);
    let own_m = zero(&mut w.own_m, m * OWN_W);
    let mut game_f = [0.0f32; GAME.len()];
    expand_u7(&x.game, &mut game_f);
    for r in 0..m {
        expand_u7(
            &x.seat[r * SEAT.len()..][..SEAT.len()],
            &mut seat_in[r * SEAT_IN..][..SEAT.len()],
        );
        if let Some(id) = x.ids[r] {
            let row = &mut seat_in[r * SEAT_IN..][OWN..GAME_AT];
            let pools = &w.pools[id * OWN_W..][..OWN_W];
            narrow(lv, q, pools, c.pool, row, &mut own_m[r * OWN_W..][..OWN_W])?;
        }
        put(seat_in, SEAT_IN, r, GAME_AT, &game_f);
        put(seat_in, SEAT_IN, r, BOARD, &w.pre[..OWN_W]);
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
    let s = Shape {
        m,
        k: SEAT_IN,
        n: HID,
    };
    let (h, h_m) = (zero(&mut w.h, m * HID), zero(&mut w.h_m, m * HID));
    act(
        lv,
        (p, q),
        Layer::Seat,
        &w.seat_in,
        s,
        (&mut w.pre, &mut w.qsc),
        (h, h_m),
    )?;
    let src = summed(q, &w.h, &mut w.pre);
    layer::context(lv, src, HID, zero(&mut w.ctx_raw, HID))?;
    let ctx = zero(&mut w.pre, HID);
    narrow(lv, q, &w.ctx_raw, c.ctx, ctx, zero(&mut w.ctx_m, HID))?;
    let trunk_in = zero(&mut w.trunk_in, m * TRUNK_IN);
    for r in 0..m {
        put(trunk_in, TRUNK_IN, r, 0, &w.h[r * HID..][..HID]);
        put(trunk_in, TRUNK_IN, r, HID, &w.pre[..HID]);
    }
    let s = Shape {
        m,
        k: TRUNK_IN,
        n: HID,
    };
    let (t, t_m) = (zero(&mut w.t, m * HID), zero(&mut w.t_m, m * HID));
    act(
        lv,
        (p, q),
        Layer::Trunk,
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
    let n = x.opts;
    let opt_in = zero(&mut w.opt_in, n * OPT_IN);
    for j in 0..n {
        expand_u7(
            &x.opt[j * OPTION.len()..][..OPTION.len()],
            &mut opt_in[j * OPT_IN..][..OPTION.len()],
        );
        for (i, &r) in x.refs[j].iter().enumerate() {
            if r != NO_OBJ {
                let r = usize::from(r);
                put(
                    opt_in,
                    OPT_IN,
                    j,
                    OPTION.len() + i * EMB,
                    &w.emb[r * EMB..][..EMB],
                );
            }
        }
        for (i, &r) in x.opt_seats[j].iter().enumerate() {
            if r != NO_SEAT {
                let r = usize::from(r);
                put(
                    opt_in,
                    OPT_IN,
                    j,
                    OPTION.len() + 3 * EMB + i * HID,
                    &w.t[r * HID..][..HID],
                );
            }
        }
    }
    let s = Shape {
        m: n,
        k: OPT_IN,
        n: HID,
    };
    let (oh, oh_m) = (zero(&mut w.oh, n * HID), zero(&mut w.oh_m, n * HID));
    act(
        lv,
        (p, q),
        Layer::Option,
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

/// Value head loss (`softmax_value_loss` when `t` is non-empty, else zero-target
/// `softmax_xent` to populate `p` with zero gradient), times `weight`.
fn value_head(
    lv: Level,
    z: &[f32],
    t: &[f32],
    weight: f32,
    p: &mut Vec<f32>,
    dz: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    if !t.is_empty() && t.len() != n {
        return Err(Error::Input("a target of another length than its head"));
    }
    let loss = if t.is_empty() {
        let zeros = vec![0.0; n];
        layer::softmax_xent(lv, z, &zeros, zero(p, n), zero(dz, n))?
    } else {
        layer::softmax_value_loss(lv, z, t, zero(p, n), zero(dz, n))?
    };
    k::scale(lv, weight, dz);
    Ok(loss * weight)
}

/// Softmax cross-entropy of `z` against `t` (zeros when `t` is empty) over
/// `mask`'s active rows (empty = all rows), times `weight`: the shares into
/// `p`, the weighted gradient into `dz`.
fn head(
    lv: Level,
    z: &[f32],
    (t, mask): (&[f32], &[bool]),
    weight: f32,
    p: &mut Vec<f32>,
    dz: &mut Vec<f32>,
) -> Result<f32, Error> {
    let n = z.len();
    if !t.is_empty() && t.len() != n {
        return Err(Error::Input("a target of another length than its head"));
    }
    if !mask.is_empty() && mask.len() != n {
        return Err(Error::Input("a mask of another length than its head"));
    }
    let zeros = vec![0.0; if t.is_empty() { n } else { 0 }];
    let t = if t.is_empty() { &zeros[..] } else { t };
    let loss = layer::softmax_xent_masked(lv, z, t, mask, zero(p, n), zero(dz, n))?;
    k::scale(lv, weight, dz);
    Ok(loss * weight)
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
    pass(lv, c, (p, None), x, t, w)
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
    pass(lv, c, (&q.deq, Some(q)), x, t, w)
}

/// The forward pass under the float weights or `q`.
fn pass(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    x: &Input,
    t: &Target<'_>,
    w: &mut Work,
) -> Result<Loss, Error> {
    finite("value target", t.value)?;
    finite("policy target", t.policy)?;
    board(lv, c, pq, x, w)?;
    trunk(lv, c, pq, x.seats, w)?;
    options(lv, pq, x, w)?;
    let value = value_head(
        lv,
        &w.logits,
        t.value,
        c.value,
        &mut w.shares,
        &mut w.d_logits,
    )?;
    let policy = head(
        lv,
        &w.policy,
        (t.policy, t.policy_mask),
        c.policy,
        &mut w.probs,
        &mut w.d_policy,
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
    let n = x.opts;
    let [doh, dpre, din, _] = &mut w.d;
    let (pw, _) = p.layer(Layer::Policy);
    let s = Shape { m: n, k: HID, n: 1 };
    layer::dense_back(
        lv,
        pw,
        &w.oh,
        &w.d_policy,
        s,
        g.layer_mut(Layer::Policy),
        Some(zero(doh, n * HID)),
    )?;
    layer::clamp_back(lv, doh, &w.oh_m, zero(dpre, n * HID))?;
    let (ow, _) = p.layer(Layer::Option);
    let s = Shape {
        m: n,
        k: OPT_IN,
        n: HID,
    };
    layer::dense_back(
        lv,
        ow,
        &w.opt_in,
        dpre,
        s,
        g.layer_mut(Layer::Option),
        Some(zero(din, n * OPT_IN)),
    )?;
    for j in 0..n {
        let row = &din[j * OPT_IN..][..OPT_IN];
        for (i, &r) in x.refs[j].iter().enumerate() {
            if r != NO_OBJ {
                let r = usize::from(r);
                k::axpy(
                    lv,
                    1.0,
                    &row[OPTION.len() + i * EMB..][..EMB],
                    &mut de[r * EMB..][..EMB],
                )?;
            }
        }
        for (i, &r) in x.opt_seats[j].iter().enumerate() {
            if r != NO_SEAT {
                let r = usize::from(r);
                let src = &row[OPTION.len() + 3 * EMB + i * HID..][..HID];
                k::axpy(lv, 1.0, src, &mut dt[r * HID..][..HID])?;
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
    let (vw, _) = p.layer(Layer::Value);
    let s = Shape { m, k: HID, n: 1 };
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
    layer::clamp_back(lv, dt, &w.t_m, zero(dpre, m * HID))?;
    let (tw, _) = p.layer(Layer::Trunk);
    let dtrunk = zero(dctx, m * TRUNK_IN);
    let s = Shape {
        m,
        k: TRUNK_IN,
        n: HID,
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
    let dh = zero(dh, m * HID);
    let mut sum = vec![0.0; HID];
    for r in 0..m {
        dh[r * HID..][..HID].copy_from_slice(&dtrunk[r * TRUNK_IN..][..HID]);
        k::axpy(lv, 1.0, &dtrunk[r * TRUNK_IN + HID..][..HID], &mut sum)?;
    }
    let dctx_raw = zero(dctx, HID);
    layer::narrow_back(lv, &sum, c.ctx, &w.ctx_m, dctx_raw)?;
    layer::spread(lv, dctx_raw, dh)?;
    layer::clamp_back(lv, dh, &w.h_m, zero(dpre, m * HID))?;
    let (sw, _) = p.layer(Layer::Seat);
    let s = Shape {
        m,
        k: SEAT_IN,
        n: HID,
    };
    layer::dense_back(
        lv,
        sw,
        &w.seat_in,
        dpre,
        s,
        g.layer_mut(Layer::Seat),
        Some(zero(dseat, m * SEAT_IN)),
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
    let [tmp, dboard, dseat, dpools] = &mut w.d;
    let dpools = zero(dpools, GROUPS * EMB);
    let dboard = zero(dboard, OWN_W);
    let tmp = zero(tmp, OWN_W);
    for r in 0..x.seats {
        let row = &dseat[r * SEAT_IN..][..SEAT_IN];
        if let Some(id) = x.ids[r] {
            layer::narrow_back(
                lv,
                &row[OWN..GAME_AT],
                c.pool,
                &w.own_m[r * OWN_W..][..OWN_W],
                tmp,
            )?;
            k::axpy(lv, 1.0, tmp, &mut dpools[id * OWN_W..][..OWN_W])?;
        }
        k::axpy(lv, 1.0, &row[BOARD..], dboard)?;
    }
    layer::narrow_back(lv, dboard, c.pool, &w.board_m, tmp)?;
    layer::spread(lv, tmp, dpools)?;
    layer::pool_back(lv, dpools, EMB, &x.groups, de)?;
    let n = x.objs * EMB;
    layer::clamp_back(lv, de, &w.emb_m, zero(&mut w.pre, n))?;
    let (ow, _) = p.layer(Layer::Obj);
    let s = Shape {
        m: x.objs,
        k: OBJ,
        n: EMB,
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
    Ok(())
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
    let loss = pass(lv, c, pq, x, t, w)?;
    let p = pq.0;
    let mut de = vec![0.0; x.objs * EMB];
    let mut dt = vec![0.0; x.seats * HID];
    options_back(lv, p, x, w, g, &mut de, &mut dt)?;
    trunk_back(lv, c, p, x.seats, w, g, &mut dt)?;
    board_back(lv, c, p, x, w, g, &mut de)?;
    Ok(loss)
}
