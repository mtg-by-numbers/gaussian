//! The best weights of a fit by held-out value loss, checked several times a
//! pass (`--checks N`).
//!
//! A pass over a small corpus can already be past the best point: a net that
//! can tell cards apart learns a deal by heart within one. Each check runs
//! the integer pass, the net that is exported, over at most [`MOST`] held-out
//! samples spread evenly over them, and keeps the weights when the value loss
//! is lower than at any check before. Ties keep the earlier.
//!
//! **Against the game's result**, whatever the fit trains toward: a loss
//! against a fitted target says how well the target was learned, and losses
//! of two targets do not compare. A sample whose game has no result is
//! skipped. The policy loss is not read.
//!
//! The checks read the weights and change none, so the steps are the ones the
//! fit takes without them; their sums are over fixed shards in order, so a
//! check is the same at any thread count.

use super::{Data, Settings};
use crate::Error;
use crate::batch::SHARDS;
use crate::batch::barrier::{check_shard, shard_bounds};
use crate::net::{Config, Work};
use crate::param::Params;
use crate::quant::Quant;
use gx_simd::Level;

/// The most held-out samples a check reads.
pub const MOST: usize = 20_000;

/// The best weights so far.
#[derive(Clone, Debug, Default)]
pub struct Best {
    checks: usize,
    threads: usize,
    /// Places in [`Data::held`].
    held: Vec<usize>,
    /// Steps a pass, and steps taken.
    pass: usize,
    steps: usize,
    best: Option<(f64, usize, Params)>,
}

/// A shard's summed loss and its samples.
type Sum = Result<(f64, usize), Error>;

/// The mean value loss of `p`'s integer pass against the games' results, over
/// the held-out samples at places `at` of `d.held`.
pub fn result_loss(
    lv: Level,
    c: &Config,
    p: &Params,
    d: &Data,
    at: &[usize],
    threads: usize,
) -> Result<f64, Error> {
    let (q, c) = (Quant::new(p)?, Config { value: 1.0, ..*c });
    let run = |s: usize, w: &mut Work| -> Sum {
        check_shard(lv, &c, &q, d, &at[shard_bounds(at.len(), s)], w)
    };
    let mut sums: Vec<Sum> = vec![Ok((0.0, 0)); SHARDS];
    let per = SHARDS.div_ceil(threads.clamp(1, SHARDS));
    std::thread::scope(|sc| {
        for (t, part) in sums.chunks_mut(per).enumerate() {
            let run = &run;
            sc.spawn(move || {
                let mut w = Work::default();
                for (i, s) in part.iter_mut().enumerate() {
                    *s = run(t * per + i, &mut w);
                }
            });
        }
    });
    let (mut sum, mut n) = (0.0, 0);
    for s in sums {
        let (x, k) = s?;
        (sum, n) = (sum + x, n + k);
    }
    Ok(sum / n.max(1) as f64)
}

impl Best {
    /// For a fit of `d` under `s`: nothing is checked when `s.checks` is 0 or
    /// no held-out game has a result.
    pub fn new(s: &Settings, d: &Data) -> Best {
        let by = d.held.len().div_ceil(MOST).max(1);
        let any = d.results.iter().any(|r| !r.is_empty());
        Best {
            checks: if any { s.checks as usize } else { 0 },
            threads: s.threads,
            held: (0..d.held.len()).step_by(by).collect(),
            pass: d.train.len().div_ceil(s.batch.max(1)).max(1),
            ..Best::default()
        }
    }

    /// After step `i` (from 0) of a pass: checks `p` via the persistent pool
    /// at `checks` even points of the pass, its last step among them.
    pub(crate) fn step_pool(
        &mut self,
        i: usize,
        c: &Config,
        pool: &mut crate::batch::pool::FitPool<'_>,
    ) -> Result<(), Error> {
        self.steps += 1;
        let n = self.pass;
        if (i + 1) * self.checks / n == i * self.checks / n {
            return Ok(());
        }
        let loss = pool.result_loss(c, &self.held)?;
        if self.best.as_ref().is_none_or(|(b, _, _)| loss < *b) {
            self.best = Some((loss, self.steps, pool.params_clone()));
        }
        Ok(())
    }

    /// After step `i` (from 0) of a pass: checks `p` at `checks` even points of
    /// the pass, its last step among them.
    pub fn step(
        &mut self,
        lv: Level,
        i: usize,
        c: &Config,
        p: &Params,
        d: &Data,
    ) -> Result<(), Error> {
        self.steps += 1;
        let n = self.pass;
        if (i + 1) * self.checks / n == i * self.checks / n {
            return Ok(());
        }
        let loss = result_loss(lv, c, p, d, &self.held, self.threads)?;
        if self.best.as_ref().is_none_or(|(b, _, _)| loss < *b) {
            self.best = Some((loss, self.steps, p.clone()));
        }
        Ok(())
    }

    /// The best check's loss and its step (from 1), when one ran.
    pub fn at(&self) -> Option<(f64, usize)> {
        self.best.as_ref().map(|&(l, step, _)| (l, step))
    }

    /// The best weights, or `last` when nothing was checked.
    pub fn take(self, last: Params) -> Params {
        self.best.map_or(last, |(_, _, p)| p)
    }
}
