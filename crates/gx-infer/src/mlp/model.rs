//! `mlp/1`'s trunk and heads, and [`Mlp`], the model.
//!
//! After the board stage (`seat_inputs`), each seat row runs the same
//! layers: the seat layer ([`Dims::seat_in`] to [`HID`]), a context (the sum over
//! the seat rows of their seat-layer outputs, `narrow`ed), the trunk (its
//! own output and the context, [`TRUNK_IN`], to [`HID`]) and the value layer
//! ([`HID`] to one logit); the logits of an observation's seat rows go
//! through [`softmax_q16`] at the value layer's shift to shares of the pot.
//! The policy head reads each option row ([`OPT_IN`]): its 16 features, the
//! embeddings of its subject, target and attacker objects, the trunk output
//! of the seat it names and the viewer's (seat id 0), each zero when there
//! is none; then the option layer ([`OPT_IN`] to [`HID`]) and the policy
//! layer ([`HID`] to one raw logit).
//!
//! `eval_batch` stacks up to [`STACK`] observations' seat rows into one
//! `gemm` a layer (a single row is bound by loading the weights); each row
//! is computed alone, so a batch row equals its observation alone.
//!
//! The widths are the net's [`Dims`] ([`HID`], [`TRUNK_IN`] and [`OPT_IN`] are
//! `mlp/1`'s); an object's and an option's row of its card table is added to
//! its layer's sums before the `requant`.

use crate::fixed::softmax_q16;
use crate::mlp::dims::{Dims, MAX_HID, Table, option_key, option_row};
use crate::mlp::front::{self, At};
use crate::mlp::{Board, Dense, EMB, OBJ, seat_inputs};
use crate::model::{
    EvalError, Heads, LOGIT_SHIFT, Model, ModelInfo, Obs, Out, Scratch, equal_shares,
};
use gx_encode::rows::ROWS_2;
use gx_simd::{Level, narrow, requant};

/// A hidden layer's width.
pub const HID: usize = 64;
/// The trunk's input: a seat row's seat-layer output and the context.
pub const TRUNK_IN: usize = 2 * HID;
/// An option row's input.
pub const OPT_IN: usize = front::OPTION.len() + 3 * EMB + 2 * HID;
/// Observations whose seat rows share one `gemm` a layer.
pub const STACK: usize = 8;

pub(super) const SEATS: usize = front::SEATS;
pub(super) const OBJECTS: usize = ROWS_2.blocks[2].rows.max();
pub(super) const OPTIONS: usize = ROWS_2.options.rows.max();

/// The bytes of each scratch part, in order.
fn bytes(d: &Dims) -> [usize; 9] {
    [
        OBJECTS * OBJ,
        OBJECTS,
        STACK * OBJECTS * d.emb,
        STACK * SEATS * d.seat_in(),
        STACK * SEATS * d.hid,
        STACK * SEATS * d.trunk_in(),
        STACK * SEATS * d.hid,
        OPTIONS * d.opt_in(),
        OPTIONS * d.hid,
    ]
}

/// The `i32` cells of each scratch part, in order.
fn cells(d: &Dims) -> [usize; 6] {
    [
        (OPTIONS * d.hid).max(OBJECTS * d.emb),
        front::GROUPS * d.emb,
        front::PLACES * d.emb,
        d.hid,
        STACK * SEATS,
        OBJECTS,
    ]
}

/// The `i32` cells of scratch a model of `d` asks for.
pub fn scratch(d: &Dims) -> usize {
    cells(d).iter().sum()
}

/// The bytes of scratch a model of `d` asks for.
pub fn scratch_bytes(d: &Dims) -> usize {
    bytes(d).iter().sum()
}

/// The layers, tables and shifts of an `mlp` net.
pub struct Layers {
    /// Its widths and table rows.
    pub dims: Dims,
    /// Object features to an embedding.
    pub obj: Dense,
    /// A seat row's input to its hidden row.
    pub seat: Dense,
    /// Hidden row and context to the trunk output.
    pub trunk: Dense,
    /// Trunk output to a value logit (its shift: the softmax's).
    pub value: Dense,
    /// An option row's input to its hidden row.
    pub option: Dense,
    /// An option's hidden row to its logit.
    pub policy: Dense,
    /// The objects' card table.
    pub cards: Table,
    /// The options' card table.
    pub opts: Table,
    /// `narrow` of a pool's sums.
    pub pool: u8,
    /// `narrow` of the context's sums.
    pub ctx: u8,
}

/// An `mlp/1` or `mlp/2` model.
pub struct Mlp {
    pub(super) info: ModelInfo,
    pub(super) level: Level,
    pub(super) l: Layers,
    pub(super) value: usize,
    pub(super) policy: Option<usize>,
}

/// Splits `n` items off the front of `rest`.
fn take<'a, T>(rest: &mut &'a mut [T], n: usize) -> &'a mut [T] {
    let (a, b) = core::mem::take(rest).split_at_mut(n);
    *rest = b;
    a
}

/// Ends with `Obs`: a kernel refused a shape the architecture checked.
pub(super) fn k<T>(r: Result<T, gx_simd::ShapeError>) -> Result<T, EvalError> {
    r.map_err(|_| EvalError::Obs)
}

/// One call's working memory, carved from the scratch.
pub(super) struct Work<'s> {
    pub(super) feats: &'s mut [u8],
    pub(super) groups: &'s mut [u8],
    pub(super) emb: &'s mut [u8],
    pub(super) seat_in: &'s mut [u8],
    pub(super) h: &'s mut [u8],
    pub(super) trunk_in: &'s mut [u8],
    pub(super) t: &'s mut [u8],
    pub(super) opt_in: &'s mut [u8],
    pub(super) opt_h: &'s mut [u8],
    pub(super) acc: &'s mut [i32],
    pub(super) pools: &'s mut [i32],
    pub(super) total: &'s mut [i32],
    pub(super) ctx: &'s mut [i32],
    pub(super) logits: &'s mut [i32],
    /// Each object's card key (the live-view path).
    pub(super) keys: &'s mut [i32],
    /// Observation `i`'s seat rows are `start[i]..start[i + 1]`.
    pub(super) start: [usize; STACK + 1],
}

impl<'s> Work<'s> {
    pub(super) fn new(s: &'s mut Scratch, d: &Dims) -> Work<'s> {
        let (mut c, mut b) = s.parts();
        let [feats, groups, emb, seat_in, h, trunk_in, t, opt_in, opt_h] =
            bytes(d).map(|n| take(&mut b, n));
        let [acc, pools, total, ctx, logits, keys] = cells(d).map(|n| take(&mut c, n));
        Work {
            feats,
            groups,
            emb,
            seat_in,
            h,
            trunk_in,
            t,
            opt_in,
            opt_h,
            acc,
            pools,
            total,
            ctx,
            logits,
            keys,
            start: [0; STACK + 1],
        }
    }
}

/// Brings a policy layer's sums from `shift` steps a doubling to
/// [`LOGIT_SHIFT`]'s.
pub(super) fn rescale_policy_logits(out: &mut [i32], shift: u8) {
    if shift == 0 || shift == LOGIT_SHIFT {
        return;
    }
    if shift < LOGIT_SHIFT {
        let up = LOGIT_SHIFT - shift;
        for z in out.iter_mut() {
            *z = (i64::from(*z) << up).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        }
    } else {
        let down = shift - LOGIT_SHIFT;
        for z in out.iter_mut() {
            *z >>= down;
        }
    }
}

impl Mlp {
    /// A model of `info` (its `value` head at `value`, its `policy` head at
    /// `policy`) over `l`, run at `level`.
    pub fn new(
        mut info: ModelInfo,
        l: Layers,
        value: usize,
        policy: Option<usize>,
        level: Level,
    ) -> Mlp {
        info.scratch = scratch(&l.dims) as u32;
        info.scratch_bytes = scratch_bytes(&l.dims) as u32;
        Mlp {
            info,
            level,
            l,
            value,
            policy,
        }
    }

    /// Up to [`STACK`] observations, their seat rows stacked.
    fn run(
        &self,
        xs: &[Obs<'_>],
        want: Heads,
        s: &mut Scratch,
        outs: &mut [Out<'_>],
    ) -> Result<(), EvalError> {
        if xs.len() != outs.len() || xs.len() > STACK {
            return Err(EvalError::Batch);
        }
        for (x, o) in xs.iter().zip(outs.iter()) {
            self.info.check_call(want, s, o)?;
            x.check(self.l.dims.schema()).map_err(|_| EvalError::Obs)?;
        }
        let mut w = Work::new(s, &self.l.dims);
        self.trunk(xs, &mut w)?;
        if want.has(self.value) {
            self.values(outs, &mut w)?;
        }
        if let Some(p) = self.policy.filter(|&p| want.has(p)) {
            let at = self.info.offset(p);
            for (i, (x, o)) in xs.iter().zip(outs.iter_mut()).enumerate() {
                let n = usize::from(x.n);
                self.policy(i, x, &mut w, &mut o.cells[at..at + n])?;
            }
        }
        Ok(())
    }

    /// The board stage of each observation, then the seat layer, the
    /// context and the trunk over every seat row at once.
    fn trunk(&self, xs: &[Obs<'_>], w: &mut Work<'_>) -> Result<(), EvalError> {
        let (lv, l, d) = (self.level, &self.l, self.l.dims);
        let (emb, hid, seat_in, trunk_in) = (d.emb, d.hid, d.seat_in(), d.trunk_in());
        for (i, x) in xs.iter().enumerate() {
            let m = usize::from(x.rows[1]).min(self.seats());
            let b = Board {
                feats: &mut *w.feats,
                groups: &mut *w.groups,
                acc: &mut *w.acc,
                pools: &mut *w.pools,
                total: &mut *w.total,
                emb: &mut w.emb[i * OBJECTS * emb..][..OBJECTS * emb],
                seat_in: &mut w.seat_in[w.start[i] * seat_in..],
            };
            k(seat_inputs(lv, x, (&l.obj, &l.cards), l.pool, m, b))?;
            w.start[i + 1] = w.start[i] + m;
        }
        let rows = w.start[xs.len()];
        let (x, acc, h) = (
            &w.seat_in[..rows * seat_in],
            &mut w.acc[..rows * hid],
            &mut w.h[..rows * hid],
        );
        k(l.seat.act(lv, x, rows, acc, h))?;
        for i in 0..xs.len() {
            let (a, z) = (w.start[i], w.start[i + 1]);
            w.ctx.fill(0);
            for hr in w.h[a * hid..z * hid].chunks_exact(hid) {
                w.ctx
                    .iter_mut()
                    .zip(hr)
                    .for_each(|(c, &v)| *c += i32::from(v));
            }
            let mut ctx_u7 = [0u8; MAX_HID];
            let ctx_u7 = &mut ctx_u7[..hid];
            if a < z {
                k(narrow(lv, w.ctx, l.ctx, ctx_u7))?;
            }
            for r in a..z {
                let row = &mut w.trunk_in[r * trunk_in..(r + 1) * trunk_in];
                row[..hid].copy_from_slice(&w.h[r * hid..(r + 1) * hid]);
                row[hid..].copy_from_slice(ctx_u7);
            }
        }
        let (x, acc, t) = (
            &w.trunk_in[..rows * trunk_in],
            &mut w.acc[..rows * hid],
            &mut w.t[..rows * hid],
        );
        k(l.trunk.act(lv, x, rows, acc, t))
    }

    /// Every seat row's value logit (one `gemm`), then each observation's
    /// shares; cells past its seat rows are 0, and no seat row is equal
    /// shares.
    fn values(&self, outs: &mut [Out<'_>], w: &mut Work<'_>) -> Result<(), EvalError> {
        let (at, len, hid) = (self.info.offset(self.value), self.seats(), self.l.dims.hid);
        let rows = w.start[outs.len()];
        k(self
            .l
            .value
            .acc(self.level, &w.t[..rows * hid], rows, &mut w.logits[..rows]))?;
        for (i, o) in outs.iter_mut().enumerate() {
            let v = &mut o.cells[at..at + len];
            let (a, z) = (w.start[i], w.start[i + 1]);
            v.fill(0);
            if a == z {
                equal_shares(v);
            } else {
                k(softmax_q16(
                    &w.logits[a..z],
                    self.l.value.shift,
                    &mut v[..z - a],
                ))?;
            }
        }
        Ok(())
    }

    /// Observation `i`'s option logits into `out` (one a row).
    fn policy(
        &self,
        i: usize,
        x: &Obs<'_>,
        w: &mut Work<'_>,
        out: &mut [i32],
    ) -> Result<(), EvalError> {
        let (n, objs) = (usize::from(x.n), usize::from(x.rows[2]));
        let (a, m) = (w.start[i], w.start[i + 1] - w.start[i]);
        let at = At::default();
        let (lv, l, d) = (self.level, &self.l, self.l.dims);
        let (emb, hid, opt_in) = (d.emb, d.hid, d.opt_in());
        for (j, row) in w.opt_in.chunks_exact_mut(opt_in).take(n).enumerate() {
            row.fill(0);
            let (f, rest) = row.split_at_mut(front::OPTION.len());
            let refs = front::option(x, j, objs, f);
            let (embs, seats) = rest.split_at_mut(3 * emb);
            let parts = [refs.subject, refs.target, refs.attacker];
            for (dst, r) in embs.chunks_exact_mut(emb).zip(parts) {
                if let Some(r) = r {
                    dst.copy_from_slice(&w.emb[(i * OBJECTS + r) * emb..][..emb]);
                }
            }
            for (dst, id) in seats.chunks_exact_mut(hid).zip([refs.seat, Some(0)]) {
                if let Some(r) = id.and_then(|id| at.seat_row(x, m, id)) {
                    dst.copy_from_slice(&w.t[(a + r) * hid..][..hid]);
                }
            }
        }
        let rows = l.opts.rows();
        let row = |j: usize| {
            let (key, verb) = option_key(&at, x, j, objs);
            option_row(key, verb, rows)
        };
        k(self.option_layer(n, row, w))?;
        k(l.policy.acc(lv, &w.opt_h[..n * hid], n, out))?;
        rescale_policy_logits(out, l.policy.shift);
        Ok(())
    }

    /// The option layer over the `n` rows of `w.opt_in`, each row's card
    /// table row (`row`) added to its sums, into `w.opt_h`.
    pub(super) fn option_layer(
        &self,
        n: usize,
        row: impl Fn(usize) -> Option<usize>,
        w: &mut Work<'_>,
    ) -> Result<(), gx_simd::ShapeError> {
        let (l, d) = (&self.l, self.l.dims);
        let (x, acc) = (&w.opt_in[..n * d.opt_in()], &mut w.acc[..n * d.hid]);
        l.option.acc(self.level, x, n, acc)?;
        if l.opts.rows() > 0 {
            for (j, a) in acc.chunks_exact_mut(d.hid).enumerate() {
                l.opts.add(self.level, row(j), a)?;
            }
        }
        let out = &mut w.opt_h[..n * d.hid];
        requant(self.level, acc, l.option.mult, l.option.shift, out)
    }

    /// The value head's cells: the seat rows it answers.
    pub(super) fn seats(&self) -> usize {
        usize::from(self.info.heads[self.value].len)
    }
}

impl Model for Mlp {
    fn info(&self) -> &ModelInfo {
        &self.info
    }

    fn eval(
        &self,
        x: &Obs<'_>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        self.run(
            core::slice::from_ref(x),
            want,
            s,
            core::slice::from_mut(out),
        )
    }

    fn eval_batch(
        &self,
        xs: &[Obs<'_>],
        want: Heads,
        s: &mut Scratch,
        outs: &mut [Out<'_>],
    ) -> Result<(), EvalError> {
        if xs.len() != outs.len() {
            return Err(EvalError::Batch);
        }
        for (x, o) in xs.chunks(STACK).zip(outs.chunks_mut(STACK)) {
            self.run(x, want, s, o)?;
        }
        Ok(())
    }

    fn eval_view(
        &self,
        v: &gx_encode::SeatView<'_>,
        p: Option<&gx_encode::view::Pending<'_>>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Option<Result<usize, EvalError>> {
        Some(self.eval_view_impl(v, p, want, s, out))
    }
}
