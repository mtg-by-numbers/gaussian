//! `mlp/1`'s trunk and heads, and [`Mlp`], the model.
//!
//! After the board stage (`seat_inputs`), each seat row runs the same
//! layers: the seat layer ([`SEAT_IN`] to [`HID`]), a context (the sum over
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

use crate::fixed::softmax_q16;
use crate::mlp::front::{self, At};
use crate::mlp::{Board, Dense, EMB, OBJ, SEAT_IN, seat_inputs};
use crate::model::{EvalError, Heads, Model, ModelInfo, Obs, Out, Scratch, equal_shares};
use gx_encode::rows::ROWS_2;
use gx_simd::{Level, narrow};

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

/// `[bytes, cells]` of each scratch part, in order.
const BYTES: [usize; 9] = [
    OBJECTS * OBJ,
    OBJECTS,
    STACK * OBJECTS * EMB,
    STACK * SEATS * SEAT_IN,
    STACK * SEATS * HID,
    STACK * SEATS * TRUNK_IN,
    STACK * SEATS * HID,
    OPTIONS * OPT_IN,
    OPTIONS * HID,
];
const CELLS: [usize; 5] = [
    OPTIONS * HID,
    front::GROUPS * EMB,
    front::PLACES * EMB,
    HID,
    STACK * SEATS,
];

/// The `i32` cells of scratch an `mlp/1` model asks for.
pub const SCRATCH: usize = {
    let (mut b, mut c, mut i) = (0, 0, 0);
    while i < BYTES.len() {
        b += BYTES[i];
        i += 1;
    }
    i = 0;
    while i < CELLS.len() {
        c += CELLS[i];
        i += 1;
    }
    let b = b.div_ceil(4);
    if b > c { b } else { c }
};

/// The layers and shifts of an `mlp/1` net.
pub struct Layers {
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
    /// `narrow` of a pool's sums.
    pub pool: u8,
    /// `narrow` of the context's sums.
    pub ctx: u8,
}

/// An `mlp/1` model.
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
    /// Observation `i`'s seat rows are `start[i]..start[i + 1]`.
    pub(super) start: [usize; STACK + 1],
}

impl<'s> Work<'s> {
    pub(super) fn new(s: &'s mut Scratch) -> Work<'s> {
        let (mut c, mut b) = s.parts();
        let [feats, groups, emb, seat_in, h, trunk_in, t, opt_in, opt_h] =
            BYTES.map(|n| take(&mut b, n));
        let [acc, pools, total, ctx, logits] = CELLS.map(|n| take(&mut c, n));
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
            start: [0; STACK + 1],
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
        info.scratch = SCRATCH as u32;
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
            x.check(&ROWS_2).map_err(|_| EvalError::Obs)?;
        }
        let mut w = Work::new(s);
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
        let (lv, l) = (self.level, &self.l);
        for (i, x) in xs.iter().enumerate() {
            let m = usize::from(x.rows[1]).min(self.seats());
            let b = Board {
                feats: &mut *w.feats,
                groups: &mut *w.groups,
                acc: &mut *w.acc,
                pools: &mut *w.pools,
                total: &mut *w.total,
                emb: &mut w.emb[i * OBJECTS * EMB..][..OBJECTS * EMB],
                seat_in: &mut w.seat_in[w.start[i] * SEAT_IN..],
            };
            k(seat_inputs(lv, x, &l.obj, l.pool, m, b))?;
            w.start[i + 1] = w.start[i] + m;
        }
        let rows = w.start[xs.len()];
        let (x, acc, h) = (
            &w.seat_in[..rows * SEAT_IN],
            &mut w.acc[..rows * HID],
            &mut w.h[..rows * HID],
        );
        k(l.seat.act(lv, x, rows, acc, h))?;
        for i in 0..xs.len() {
            let (a, z) = (w.start[i], w.start[i + 1]);
            w.ctx.fill(0);
            for hr in w.h[a * HID..z * HID].as_chunks::<HID>().0 {
                w.ctx
                    .iter_mut()
                    .zip(hr)
                    .for_each(|(c, &v)| *c += i32::from(v));
            }
            let mut ctx_u7 = [0u8; HID];
            if a < z {
                k(narrow(lv, w.ctx, l.ctx, &mut ctx_u7))?;
            }
            for r in a..z {
                let row = &mut w.trunk_in[r * TRUNK_IN..(r + 1) * TRUNK_IN];
                row[..HID].copy_from_slice(&w.h[r * HID..(r + 1) * HID]);
                row[HID..].copy_from_slice(&ctx_u7);
            }
        }
        let (x, acc, t) = (
            &w.trunk_in[..rows * TRUNK_IN],
            &mut w.acc[..rows * HID],
            &mut w.t[..rows * HID],
        );
        k(l.trunk.act(lv, x, rows, acc, t))
    }

    /// Every seat row's value logit (one `gemm`), then each observation's
    /// shares; cells past its seat rows are 0, and no seat row is equal
    /// shares.
    fn values(&self, outs: &mut [Out<'_>], w: &mut Work<'_>) -> Result<(), EvalError> {
        let (at, len) = (self.info.offset(self.value), self.seats());
        let rows = w.start[outs.len()];
        k(self
            .l
            .value
            .acc(self.level, &w.t[..rows * HID], rows, &mut w.logits[..rows]))?;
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
        for (j, row) in w
            .opt_in
            .as_chunks_mut::<OPT_IN>()
            .0
            .iter_mut()
            .take(n)
            .enumerate()
        {
            row.fill(0);
            let (f, rest) = row.split_at_mut(front::OPTION.len());
            let refs = front::option(x, j, objs, f);
            let (embs, seats) = rest.split_at_mut(3 * EMB);
            let parts = [refs.subject, refs.target, refs.attacker];
            for (dst, r) in embs.as_chunks_mut::<EMB>().0.iter_mut().zip(parts) {
                if let Some(r) = r {
                    dst.copy_from_slice(&w.emb[(i * OBJECTS + r) * EMB..][..EMB]);
                }
            }
            for (dst, id) in seats
                .as_chunks_mut::<HID>()
                .0
                .iter_mut()
                .zip([refs.seat, Some(0)])
            {
                if let Some(r) = id.and_then(|id| at.seat_row(x, m, id)) {
                    dst.copy_from_slice(&w.t[(a + r) * HID..][..HID]);
                }
            }
        }
        let (lv, l) = (self.level, &self.l);
        k(l.option.act(
            lv,
            &w.opt_in[..n * OPT_IN],
            n,
            &mut w.acc[..n * HID],
            &mut w.opt_h[..n * HID],
        ))?;
        k(l.policy.acc(lv, &w.opt_h[..n * HID], n, out))?;
        let shift = l.policy.shift;
        if shift != 0 && shift != crate::model::LOGIT_SHIFT {
            if shift < crate::model::LOGIT_SHIFT {
                let up = crate::model::LOGIT_SHIFT - shift;
                for z in out.iter_mut() {
                    *z = (i64::from(*z) << up).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                        as i32;
                }
            } else {
                let down = shift - crate::model::LOGIT_SHIFT;
                for z in out.iter_mut() {
                    *z >>= down;
                }
            }
        }
        Ok(())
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
