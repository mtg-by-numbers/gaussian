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

use crate::input::Input;
use crate::layer::{self, Shape};
use crate::param::{Layer, Params};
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
}

impl Default for Config {
    /// Pool shift 3, context shift 2 (four full seat rows fill it), both
    /// losses at weight 1.
    fn default() -> Config {
        Config {
            pool: 3,
            ctx: 2,
            value: 1.0,
            policy: 1.0,
        }
    }
}

/// What a sample is trained toward; an empty slice trains no head.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target<'a> {
    /// Each seat row's share (non-negative, summing to 1).
    pub value: &'a [f32],
    /// Each option's share of the visits (non-negative, summing to 1).
    pub policy: &'a [f32],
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

/// The board stage: embeddings, pools and every seat row's input.
fn board(lv: Level, c: &Config, p: &Params, x: &Input, w: &mut Work) -> Result<(), Error> {
    let (ow, ob) = p.layer(Layer::Obj);
    let s = Shape {
        m: x.objs,
        k: OBJ,
        n: EMB,
    };
    layer::dense(lv, ow, ob, &x.feats, s, zero(&mut w.pre, x.objs * EMB))?;
    let n = x.objs * EMB;
    layer::clamp(lv, &w.pre, 1.0, zero(&mut w.emb, n), zero(&mut w.emb_m, n))?;
    layer::pool(lv, &w.emb, EMB, &x.groups, zero(&mut w.pools, GROUPS * EMB))?;
    layer::context(lv, &w.pools, OWN_W, zero(&mut w.total, OWN_W))?;
    let board = zero(&mut w.pre, OWN_W);
    layer::narrow(lv, &w.total, c.pool, board, zero(&mut w.board_m, OWN_W))?;
    let m = x.seats;
    let seat_in = zero(&mut w.seat_in, m * SEAT_IN);
    let own_m = zero(&mut w.own_m, m * OWN_W);
    for r in 0..m {
        put(
            seat_in,
            SEAT_IN,
            r,
            0,
            &x.seat[r * SEAT.len()..][..SEAT.len()],
        );
        if let Some(id) = x.ids[r] {
            let row = &mut seat_in[r * SEAT_IN..][OWN..GAME_AT];
            let pools = &w.pools[id * OWN_W..][..OWN_W];
            layer::narrow(lv, pools, c.pool, row, &mut own_m[r * OWN_W..][..OWN_W])?;
        }
        put(seat_in, SEAT_IN, r, GAME_AT, &x.game[..GAME.len()]);
        put(seat_in, SEAT_IN, r, BOARD, &w.pre[..OWN_W]);
    }
    Ok(())
}

/// The seat layer, the context, the trunk and the value logits.
fn trunk(lv: Level, c: &Config, p: &Params, m: usize, w: &mut Work) -> Result<(), Error> {
    let (sw, sb) = p.layer(Layer::Seat);
    let s = Shape {
        m,
        k: SEAT_IN,
        n: HID,
    };
    layer::dense(lv, sw, sb, &w.seat_in, s, zero(&mut w.pre, m * HID))?;
    layer::clamp(
        lv,
        &w.pre,
        1.0,
        zero(&mut w.h, m * HID),
        zero(&mut w.h_m, m * HID),
    )?;
    layer::context(lv, &w.h, HID, zero(&mut w.ctx_raw, HID))?;
    let ctx = zero(&mut w.pre, HID);
    layer::narrow(lv, &w.ctx_raw, c.ctx, ctx, zero(&mut w.ctx_m, HID))?;
    let trunk_in = zero(&mut w.trunk_in, m * TRUNK_IN);
    for r in 0..m {
        put(trunk_in, TRUNK_IN, r, 0, &w.h[r * HID..][..HID]);
        put(trunk_in, TRUNK_IN, r, HID, &w.pre[..HID]);
    }
    let (tw, tb) = p.layer(Layer::Trunk);
    let s = Shape {
        m,
        k: TRUNK_IN,
        n: HID,
    };
    layer::dense(lv, tw, tb, &w.trunk_in, s, zero(&mut w.pre, m * HID))?;
    layer::clamp(
        lv,
        &w.pre,
        1.0,
        zero(&mut w.t, m * HID),
        zero(&mut w.t_m, m * HID),
    )?;
    let (vw, vb) = p.layer(Layer::Value);
    layer::dense(
        lv,
        vw,
        vb,
        &w.t,
        Shape { m, k: HID, n: 1 },
        zero(&mut w.logits, m),
    )?;
    Ok(())
}

/// Each option row's input, the option layer and the policy logits.
fn options(lv: Level, p: &Params, x: &Input, w: &mut Work) -> Result<(), Error> {
    let n = x.opts;
    let opt_in = zero(&mut w.opt_in, n * OPT_IN);
    for j in 0..n {
        put(
            opt_in,
            OPT_IN,
            j,
            0,
            &x.opt[j * OPTION.len()..][..OPTION.len()],
        );
        for (i, r) in x.refs[j].iter().enumerate() {
            if let Some(r) = *r {
                put(
                    opt_in,
                    OPT_IN,
                    j,
                    OPTION.len() + i * EMB,
                    &w.emb[r * EMB..][..EMB],
                );
            }
        }
        for (i, r) in x.opt_seats[j].iter().enumerate() {
            if let Some(r) = *r {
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
    let (ow, ob) = p.layer(Layer::Option);
    let s = Shape {
        m: n,
        k: OPT_IN,
        n: HID,
    };
    layer::dense(lv, ow, ob, &w.opt_in, s, zero(&mut w.pre, n * HID))?;
    layer::clamp(
        lv,
        &w.pre,
        1.0,
        zero(&mut w.oh, n * HID),
        zero(&mut w.oh_m, n * HID),
    )?;
    let (pw, pb) = p.layer(Layer::Policy);
    layer::dense(
        lv,
        pw,
        pb,
        &w.oh,
        Shape { m: n, k: HID, n: 1 },
        zero(&mut w.policy, n),
    )?;
    Ok(())
}

/// Softmax cross-entropy of `z` against `t` (zeros when `t` is empty) times
/// `weight`: the shares into `p`, the weighted gradient into `dz`.
fn head(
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
    let zeros = vec![0.0; if t.is_empty() { n } else { 0 }];
    let t = if t.is_empty() { &zeros[..] } else { t };
    let loss = layer::softmax_xent(lv, z, t, zero(p, n), zero(dz, n))?;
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
    finite("value target", t.value)?;
    finite("policy target", t.policy)?;
    board(lv, c, p, x, w)?;
    trunk(lv, c, p, x.seats, w)?;
    options(lv, p, x, w)?;
    let value = head(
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
        t.policy,
        c.policy,
        &mut w.probs,
        &mut w.d_policy,
    )?;
    Ok(Loss { value, policy })
}
