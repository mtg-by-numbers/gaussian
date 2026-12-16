//! A minibatch's gradient in fixed shards, reduced in shard order, and a
//! training step: the same weights at any thread count.
//!
//! Design: the nets plan's trainer section ("shards, not threads"); module
//! map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A batch of `n` samples is [`SHARDS`] shards, shard `s` the samples
//! `s n / SHARDS .. (s + 1) n / SHARDS` (some empty when `n` is small): the
//! split depends on `n` alone. A shard's samples add into its own gradient
//! in order; thread `t` of `T` takes shards `t, t + T, ...`; then the shards'
//! gradients and losses add in shard order and the sums are scaled by `1 /
//! n`. Which thread ran a shard changes no bit of it, so the mean gradient,
//! and every weight after it, is the same at any thread count.

use crate::cards::Touched;
use crate::input::Input;
use crate::net::{self, Config, Loss, Target, Work};
use crate::optim::Optim;
use crate::param::Params;
use crate::quant::Quant;
use crate::{Error, finite};
use gx_infer::mlp::Dims;
use gx_simd::Level;
use gx_simd::f32 as k;

/// Shards a minibatch splits into, whatever the thread count.
pub const SHARDS: usize = 64;

/// One sample: its input and what it is trained toward.
#[derive(Clone, Copy, Debug)]
pub struct Sample<'a> {
    /// The observation through the front end.
    pub input: &'a Input,
    /// Its targets.
    pub target: Target<'a>,
}

/// Reusable buffers for [`grad_with`] and [`step_with`], avoiding
/// per-minibatch heap allocations across the [`SHARDS`] shards.
#[derive(Clone, Debug)]
pub struct BatchWork {
    shards: Vec<Params>,
    touched: Vec<Touched>,
    works: Vec<Work>,
    losses: Vec<Loss>,
    errs: Vec<Option<Error>>,
    quant: Option<Quant>,
    /// The reduced gradient from the last call.
    pub grad: Params,
}

impl Default for BatchWork {
    fn default() -> BatchWork {
        BatchWork::new(1)
    }
}

impl BatchWork {
    /// Allocates reusable buffers for `threads` worker threads (clamped to
    /// `1..=SHARDS`).
    pub fn new(threads: usize) -> BatchWork {
        let threads = threads.clamp(1, SHARDS);
        let n_shards = if threads <= 1 { 1 } else { SHARDS };
        BatchWork {
            shards: (0..n_shards).map(|_| Params::zeros()).collect(),
            touched: vec![Touched::default(); n_shards],
            works: (0..threads).map(|_| Work::default()).collect(),
            losses: vec![Loss::default(); SHARDS],
            errs: vec![None; SHARDS],
            quant: None,
            grad: Params::zeros(),
        }
    }

    /// Sizes the buffers for `threads` and for a net of widths `dims`.
    fn ensure(&mut self, threads: usize, dims: Dims) {
        let threads = threads.clamp(1, SHARDS);
        if self.grad.dims != dims {
            self.grad = Params::zeros_of(dims);
            self.shards.clear();
        }
        let n_shards = if threads <= 1 { 1 } else { SHARDS };
        if self.shards.len() < n_shards {
            self.touched.clear();
            self.shards.clear();
            self.shards.resize_with(n_shards, || Params::zeros_of(dims));
            self.touched.resize(n_shards, Touched::default());
        }
        if self.works.len() < threads {
            self.works.resize_with(threads, Work::default);
        }
        if self.losses.len() < SHARDS {
            self.losses.resize(SHARDS, Loss::default());
        }
        if self.errs.len() < SHARDS {
            self.errs.resize(SHARDS, None);
        }
    }
}

/// Shard `s`'s samples of `batch`.
fn shard<'b, 'a>(batch: &'b [Sample<'a>], s: usize) -> &'b [Sample<'a>] {
    let n = batch.len();
    &batch[s * n / SHARDS..(s + 1) * n / SHARDS]
}

/// A shard's summed losses and gradient into `(w, g)`: under `p`, or under
/// `q` when the config trains through the integer net.
fn run_into(
    lv: Level,
    c: &Config,
    (p, q): (&Params, Option<&Quant>),
    samples: &[Sample<'_>],
    w: &mut Work,
    (g, touched): (&mut Params, &mut Touched),
) -> Result<Loss, Error> {
    touched.clear(g);
    touched.note(p, samples.iter().map(|x| x.input));
    let mut loss = Loss::default();
    for x in samples {
        let (input, t) = (x.input, &x.target);
        let l = match q {
            Some(q) => net::loss_grad_quant(lv, c, q, input, t, w, g)?,
            None => net::loss_grad(lv, c, p, input, t, w, g)?,
        };
        loss.value += l.value;
        loss.policy += l.policy;
    }
    Ok(loss)
}

/// Runs all shards sequentially without spawning threads, reducing in shard
/// order into `bw.grad`.
fn run_serial(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    batch: &[Sample<'_>],
    bw: &mut BatchWork,
) -> Result<Loss, Error> {
    let mut loss = Loss::default();
    let (g0, t0, w0) = (&mut bw.shards[0], &mut bw.touched[0], &mut bw.works[0]);
    for s in 0..SHARDS {
        let samples = shard(batch, s);
        if samples.is_empty() {
            continue;
        }
        let l = run_into(lv, c, pq, samples, w0, (g0, t0))?;
        loss.value += l.value;
        loss.policy += l.policy;
        t0.reduce(lv, g0, &mut bw.grad)?;
    }
    Ok(loss)
}

/// Runs all shards across `threads` scoped threads and reduces in shard
/// order into `bw.grad`.
fn run_parallel(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    batch: &[Sample<'_>],
    threads: usize,
    bw: &mut BatchWork,
) -> Result<Loss, Error> {
    let per = SHARDS.div_ceil(threads);
    bw.errs.fill(None);
    std::thread::scope(|sc| {
        let shard_chunks = bw.shards[..SHARDS].chunks_mut(per);
        let touched_chunks = bw.touched[..SHARDS].chunks_mut(per);
        let loss_chunks = bw.losses[..SHARDS].chunks_mut(per);
        let err_chunks = bw.errs[..SHARDS].chunks_mut(per);
        let works = bw.works.iter_mut();
        for (chunk_idx, ((((gs, ts), ls), es), w)) in shard_chunks
            .zip(touched_chunks)
            .zip(loss_chunks)
            .zip(err_chunks)
            .zip(works)
            .enumerate()
        {
            let base = chunk_idx * per;
            sc.spawn(move || {
                for ((off, (g, t)), (l, e)) in gs
                    .iter_mut()
                    .zip(ts.iter_mut())
                    .enumerate()
                    .zip(ls.iter_mut().zip(es.iter_mut()))
                {
                    let samples = shard(batch, base + off);
                    if samples.is_empty() {
                        *l = Loss::default();
                        continue;
                    }
                    match run_into(lv, c, pq, samples, w, (g, t)) {
                        Ok(val) => *l = val,
                        Err(err) => *e = Some(err),
                    }
                }
            });
        }
    });
    let mut loss = Loss::default();
    for s in 0..SHARDS {
        if let Some(e) = bw.errs[s] {
            return Err(e);
        }
        if shard(batch, s).is_empty() {
            continue;
        }
        loss.value += bw.losses[s].value;
        loss.policy += bw.losses[s].policy;
        bw.touched[s].reduce(lv, &bw.shards[s], &mut bw.grad)?;
    }
    Ok(loss)
}

/// Like [`grad`], reusing `bw`'s shard buffers and writing the reduced
/// gradient into `bw.grad`.
///
/// Each head's loss and gradient are averaged over the samples in `batch`
/// that carry a target for that head (`n_val`, `n_pol`) so missing targets
/// do not dilute the other head's gradient; when every sample carries both
/// targets this matches scaling the sum by `1 / batch.len()`.
pub fn grad_with(
    lv: Level,
    c: &Config,
    p: &Params,
    batch: &[Sample<'_>],
    threads: usize,
    bw: &mut BatchWork,
) -> Result<Loss, Error> {
    if batch.is_empty() {
        return Err(Error::Input("an empty batch"));
    }
    let threads = threads.clamp(1, SHARDS);
    bw.ensure(threads, p.dims);
    let n_val = batch.iter().filter(|x| !x.target.value.is_empty()).count();
    let n_pol = batch.iter().filter(|x| !x.target.policy.is_empty()).count();
    let uniform_heads = n_val == batch.len() && n_pol == batch.len();
    let c_eff = if uniform_heads {
        *c
    } else {
        Config {
            value: if n_val > 0 {
                c.value / n_val as f32
            } else {
                0.0
            },
            policy: if n_pol > 0 {
                c.policy / n_pol as f32
            } else {
                0.0
            },
            ..*c
        }
    };
    let mut quant_slot = bw.quant.take();
    if c.quant {
        match &mut quant_slot {
            Some(q) => q.refresh_at(lv, p, true, None)?,
            None => quant_slot = Some(Quant::new(p)?),
        }
    }
    let pq = (p, if c.quant { quant_slot.as_ref() } else { None });
    bw.grad.data.fill(0.0);
    let res = if threads <= 1 {
        run_serial(lv, &c_eff, pq, batch, bw)
    } else {
        run_parallel(lv, &c_eff, pq, batch, threads, bw)
    };
    bw.quant = quant_slot;
    let mut loss = res?;
    if uniform_heads {
        let inv = 1.0 / batch.len() as f32;
        k::scale(lv, inv, &mut bw.grad.data);
        loss.value *= inv;
        loss.policy *= inv;
    }
    finite("loss", &[loss.value, loss.policy])?;
    finite("gradient", &bw.grad.data)?;
    Ok(loss)
}

/// The mean losses and gradient of `batch` under `p`, its shards run on
/// `threads` threads (1 to [`SHARDS`]; 0 counts as 1). Under
/// [`Config::quant`] the weights are rounded once ([`Quant::new`]) and every
/// shard runs the integer net's forward pass. The first error by shard
/// order, or a mean that is not finite, is refused.
pub fn grad(
    lv: Level,
    c: &Config,
    p: &Params,
    batch: &[Sample<'_>],
    threads: usize,
) -> Result<(Loss, Params), Error> {
    let mut bw = BatchWork::new(threads);
    let loss = grad_with(lv, c, p, batch, threads, &mut bw)?;
    Ok((loss, bw.grad))
}

/// One training step reusing `bw`: `batch`'s mean gradient ([`grad_with`]),
/// then `opt`'s update of `p`. Returns the mean losses before the update; on
/// a refusal `p` is unchanged.
pub fn step_with(
    lv: Level,
    c: &Config,
    p: &mut Params,
    batch: &[Sample<'_>],
    threads: usize,
    opt: &mut dyn Optim,
    bw: &mut BatchWork,
) -> Result<Loss, Error> {
    let loss = grad_with(lv, c, p, batch, threads, bw)?;
    opt.step(lv, p, &bw.grad)?;
    Ok(loss)
}

/// One training step: `batch`'s mean gradient ([`grad`]), then `opt`'s
/// update of `p`. Returns the mean losses before the update; on a refusal
/// `p` is unchanged.
pub fn step(
    lv: Level,
    c: &Config,
    p: &mut Params,
    batch: &[Sample<'_>],
    threads: usize,
    opt: &mut dyn Optim,
) -> Result<Loss, Error> {
    let mut bw = BatchWork::new(threads);
    step_with(lv, c, p, batch, threads, opt, &mut bw)
}
