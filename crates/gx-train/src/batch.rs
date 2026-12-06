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

use crate::input::Input;
use crate::net::{self, Config, Loss, Target, Work};
use crate::optim::Optim;
use crate::param::Params;
use crate::quant::Quant;
use crate::{Error, finite};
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

/// Shard `s`'s samples of `batch`.
fn shard<'b, 'a>(batch: &'b [Sample<'a>], s: usize) -> &'b [Sample<'a>] {
    let n = batch.len();
    &batch[s * n / SHARDS..(s + 1) * n / SHARDS]
}

/// A shard's summed losses and gradient: under `p`, or under `q` when the
/// config trains through the integer net.
fn run(
    lv: Level,
    c: &Config,
    (p, q): (&Params, Option<&Quant>),
    samples: &[Sample<'_>],
) -> Result<(Loss, Params), Error> {
    let (mut loss, mut g, mut w) = (Loss::default(), Params::zeros(), Work::default());
    for x in samples {
        let (input, t) = (x.input, &x.target);
        let l = match q {
            Some(q) => net::loss_grad_quant(lv, c, q, input, t, &mut w, &mut g)?,
            None => net::loss_grad(lv, c, p, input, t, &mut w, &mut g)?,
        };
        loss.value += l.value;
        loss.policy += l.policy;
    }
    Ok((loss, g))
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
    if batch.is_empty() {
        return Err(Error::Input("an empty batch"));
    }
    let threads = threads.clamp(1, SHARDS);
    let q = if c.quant { Some(Quant::new(p)?) } else { None };
    let q = q.as_ref();
    let mut shards: Vec<Option<Result<(Loss, Params), Error>>> = vec![None; SHARDS];
    std::thread::scope(|sc| {
        let runs: Vec<_> = (0..threads)
            .map(|t| {
                sc.spawn(move || {
                    (t..SHARDS)
                        .step_by(threads)
                        .map(|s| (s, run(lv, c, (p, q), shard(batch, s))))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for r in runs {
            let done = r.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            done.into_iter().for_each(|(s, r)| shards[s] = Some(r));
        }
    });
    let (mut loss, mut g) = (Loss::default(), Params::zeros());
    for r in shards {
        let (l, gs) = r.ok_or(Error::Input("a shard not run"))??;
        loss.value += l.value;
        loss.policy += l.policy;
        k::axpy(lv, 1.0, &gs.data, &mut g.data)?;
    }
    let inv = 1.0 / batch.len() as f32;
    k::scale(lv, inv, &mut g.data);
    loss.value *= inv;
    loss.policy *= inv;
    finite("loss", &[loss.value, loss.policy])?;
    finite("gradient", &g.data)?;
    Ok((loss, g))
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
    let (loss, g) = grad(lv, c, p, batch, threads)?;
    opt.step(lv, p, &g)?;
    Ok(loss)
}
