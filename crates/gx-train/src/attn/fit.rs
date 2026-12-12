//! Deterministic sharded training loop, parallel OOS evaluation, best-epoch
//! selection, and export report for `attn/1`.

use gx_infer::kit::Owned;
use gx_simd::Level;
use gx_simd::f32 as k;

use crate::Error;
use crate::attn::AttnTrainCfg;
pub use crate::attn::data::{AttnData, SampleTargets};
use crate::attn::input::InputScratch;
use crate::attn::model::{self, AttnLoss, AttnWork};
use crate::attn::param::AttnParams;
use crate::attn::quant;
use crate::batch::SHARDS;
use crate::export::Agreement;
use crate::finite;
use crate::fit::{LrDecay, Policy, Value, shuffle};

/// All hyperparameters for an `attn/1` training run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttnSettings {
    pub seed: u64,
    pub epochs: u32,
    pub batch: usize,
    pub lr: f32,
    pub lr_decay: LrDecay,
    pub grad_clip: f32,
    pub weight_decay: f32,
    pub holdout: f64,
    /// Subsample every Nth training sample deterministically per game (`1` = all).
    pub stride: usize,
    /// Export the best OOS epoch weights instead of the final epoch when held-out eval is present.
    pub best_epoch: bool,
    pub threads: usize,
    pub agree: usize,
    /// Explicit per-seat value target (`None` derives from `cfg.val_mix`).
    pub value: Option<Value>,
    /// Policy target (`Visits`, `CompletedQ`, or `None`).
    pub policy: Policy,
    /// Take the policy softmax over each record's marked root candidates only
    /// (unmarked records use every option row).
    pub cand_mask: bool,
    pub cfg: AttnTrainCfg,
}

impl AttnSettings {
    /// Effective per-seat value target (`self.value`, else derived from `cfg.val_mix`).
    pub fn resolved_value(&self) -> Value {
        self.value
            .unwrap_or_else(|| Value::from_root_mix(self.cfg.val_mix))
    }
}

impl Default for AttnSettings {
    fn default() -> Self {
        AttnSettings {
            seed: 1,
            epochs: 4,
            batch: 256,
            lr: 1e-3,
            lr_decay: LrDecay::Cosine,
            grad_clip: 1.0,
            weight_decay: 2e-2,
            holdout: 0.1,
            stride: 1,
            best_epoch: true,
            threads: 1,
            agree: 1_000,
            value: None,
            policy: Policy::Visits,
            cand_mask: true,
            cfg: AttnTrainCfg::default(),
        }
    }
}

/// OOS validation metrics reported each epoch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EvalMetrics {
    pub brier_all: f64,
    pub brier_t1_12: f64,
    pub pol_xe: f64,
    pub pol_top1: f64,
    pub q_regret_pp: f64,
    pub val_samples: u64,
    pub t1_12_samples: u64,
    pub pol_samples: u64,
    pub q_samples: u64,
}

/// One epoch's summary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttnEpoch {
    pub epoch: u32,
    pub lr: f32,
    pub train_val: f64,
    pub train_pol: f64,
    pub eval: EvalMetrics,
    /// `true` when this epoch set a new best OOS score.
    pub best: bool,
}

/// Final export and agreement report.
#[derive(Clone, Debug)]
pub struct AttnReport {
    pub file: Vec<u8>,
    pub agree: Agreement,
    pub eval: EvalMetrics,
}

/// The index of the first largest value of `x` over the rows `mask` marks
/// (all rows when `mask` is empty).
fn first_max(x: &[f32], mask: &[bool]) -> usize {
    let on = |i: usize| mask.is_empty() || mask[i];
    (0..x.len())
        .fold(usize::MAX, |b, i| {
            if on(i) && (b == usize::MAX || x[i] > x[b]) {
                i
            } else {
                b
            }
        })
        .min(x.len().saturating_sub(1))
}

fn oos_score(m: &EvalMetrics, pol_active: bool) -> f64 {
    match (m.val_samples > 0, pol_active && m.pol_samples > 0) {
        (true, true) => m.brier_all + 0.5 * m.pol_xe,
        (true, false) => m.brier_all,
        (false, true) => m.pol_xe,
        (false, false) => f64::INFINITY,
    }
}

#[derive(Clone, Copy, Default)]
struct EvalAccum {
    brier_sum: f64,
    brier_early_sum: f64,
    pol_xe_sum: f64,
    pol_top1_hits: u64,
    q_regret_sum: f64,
    val_samples: u64,
    t1_12_samples: u64,
    pol_samples: u64,
    q_samples: u64,
}

impl EvalAccum {
    fn add_assign(&mut self, o: EvalAccum) {
        self.brier_sum += o.brier_sum;
        self.brier_early_sum += o.brier_early_sum;
        self.pol_xe_sum += o.pol_xe_sum;
        self.pol_top1_hits += o.pol_top1_hits;
        self.q_regret_sum += o.q_regret_sum;
        self.val_samples += o.val_samples;
        self.t1_12_samples += o.t1_12_samples;
        self.pol_samples += o.pol_samples;
        self.q_samples += o.q_samples;
    }

    fn finish(self) -> EvalMetrics {
        EvalMetrics {
            brier_all: self.brier_sum / self.val_samples.max(1) as f64,
            brier_t1_12: self.brier_early_sum / self.t1_12_samples.max(1) as f64,
            pol_xe: self.pol_xe_sum / self.pol_samples.max(1) as f64,
            pol_top1: 100.0 * self.pol_top1_hits as f64 / self.pol_samples.max(1) as f64,
            q_regret_pp: 100.0 * self.q_regret_sum / self.q_samples.max(1) as f64,
            val_samples: self.val_samples,
            t1_12_samples: self.t1_12_samples,
            pol_samples: self.pol_samples,
            q_samples: self.q_samples,
        }
    }
}

/// The best visited option's Q less option `pred`'s, when `pred` was visited
/// and the Q rows match the options.
fn q_regret(opt_q: &[f32], visited: &[bool], pred: usize) -> Option<f32> {
    if opt_q.len() != visited.len() || !*visited.get(pred)? {
        return None;
    }
    let best = opt_q
        .iter()
        .zip(visited)
        .filter_map(|(&q, &ok)| ok.then_some(q))
        .reduce(f32::max)?;
    Some((best - opt_q[pred]).max(0.0))
}

fn eval_slice(
    lv: Level,
    eval_cfg: &AttnTrainCfg,
    p: &AttnParams,
    d: &AttnData,
    indices: &[usize],
    w: &mut AttnWork,
    sc: &mut InputScratch,
) -> Result<EvalAccum, Error> {
    let mut a = EvalAccum::default();
    for &idx in indices {
        d.encode_sample(idx, sc)?;
        let x = &sc.input;
        let st = &d.targets[idx];
        let t = d.target_ref(idx, None);
        let loss = model::forward(lv, eval_cfg, p, x, &t, w)?;

        let outcome = st.outcome();
        if outcome.len() == x.seats && x.seats > 0 {
            let mut sq = 0.0f64;
            for (&pred, &obs) in w.val_probs.iter().zip(outcome) {
                let diff = f64::from(pred) - f64::from(obs);
                sq += diff * diff;
            }
            a.brier_sum += sq;
            a.val_samples += 1;
            if (1..=12).contains(&st.turn) {
                a.brier_early_sum += sq;
                a.t1_12_samples += 1;
            }
        }

        let policy = d.policy_slice(st);
        let mask = d.policy_mask_slice(st);
        let active = mask.iter().filter(|&&m| m).count();
        if active >= 2 && policy.len() == x.opts {
            a.pol_xe_sum += f64::from(loss.policy);
            a.pol_samples += 1;
            let pred_a = first_max(&w.pol_logits[..x.opts], mask);
            if pred_a == first_max(&policy[..x.opts], mask) {
                a.pol_top1_hits += 1;
            }
            let (opt_q, opt_q_mask) = d.opt_q_slice(st);
            if let Some(r) = q_regret(opt_q, opt_q_mask, pred_a) {
                a.q_regret_sum += f64::from(r);
                a.q_samples += 1;
            }
        }
    }
    Ok(a)
}

fn evaluate_with_work(
    lv: Level,
    p: &AttnParams,
    d: &AttnData,
    indices: &[usize],
    threads: usize,
    works: &mut [AttnWork],
    scratches: &mut [InputScratch],
) -> Result<EvalMetrics, Error> {
    if indices.is_empty() {
        return Ok(EvalMetrics::default());
    }
    let eval_cfg = AttnTrainCfg {
        model: p.layout.cfg,
        val_drop: 0.0,
        val_smooth: 0.0,
        aux: false,
        ..AttnTrainCfg::default()
    };
    let threads = threads
        .clamp(1, SHARDS)
        .min(works.len())
        .min(scratches.len());
    let mut total = EvalAccum::default();

    if threads <= 1 {
        let (w0, sc0) = (&mut works[0], &mut scratches[0]);
        for s in 0..SHARDS {
            let slice = shard_slice(indices, s);
            if slice.is_empty() {
                continue;
            }
            total.add_assign(eval_slice(lv, &eval_cfg, p, d, slice, w0, sc0)?);
        }
    } else {
        let per = SHARDS.div_ceil(threads);
        let mut accums = vec![EvalAccum::default(); SHARDS];
        let mut errs: Vec<Option<Error>> = vec![None; SHARDS];
        std::thread::scope(|scope| {
            for (chunk_idx, (((ac, es), w), sc)) in accums
                .chunks_mut(per)
                .zip(errs.chunks_mut(per))
                .zip(works.iter_mut())
                .zip(scratches.iter_mut())
                .enumerate()
            {
                let base = chunk_idx * per;
                scope.spawn(move || {
                    for (off, (a_out, e_out)) in ac.iter_mut().zip(es.iter_mut()).enumerate() {
                        let s = base + off;
                        let slice = shard_slice(indices, s);
                        if slice.is_empty() {
                            continue;
                        }
                        match eval_slice(lv, &eval_cfg, p, d, slice, w, sc) {
                            Ok(v) => *a_out = v,
                            Err(err) => {
                                *e_out = Some(err);
                                break;
                            }
                        }
                    }
                });
            }
        });
        for s in 0..SHARDS {
            if let Some(e) = errs[s] {
                return Err(e);
            }
            total.add_assign(accums[s]);
        }
    }
    Ok(total.finish())
}

/// Evaluates `p` on `indices` in parallel across `threads` (deterministic shard reduction).
pub fn evaluate_parallel(
    lv: Level,
    p: &AttnParams,
    d: &AttnData,
    indices: &[usize],
    threads: usize,
) -> Result<EvalMetrics, Error> {
    let t = threads.clamp(1, SHARDS);
    let mut works: Vec<AttnWork> = (0..t).map(|_| AttnWork::default()).collect();
    let mut scratches: Vec<InputScratch> = (0..t).map(|_| InputScratch::default()).collect();
    evaluate_with_work(lv, p, d, indices, t, &mut works, &mut scratches)
}

/// Evaluates `p` on `indices` (no dropout, no label smoothing).
pub fn evaluate(
    lv: Level,
    p: &AttnParams,
    d: &AttnData,
    indices: &[usize],
) -> Result<EvalMetrics, Error> {
    evaluate_parallel(lv, p, d, indices, 1)
}

/// AdamW optimizer over flat `f32` slices.
struct FlatAdam {
    lr: f32,
    b1: f32,
    b2: f32,
    eps: f32,
    wd: f32,
    pow1: f32,
    pow2: f32,
    m: Vec<f32>,
    v: Vec<f32>,
}

impl FlatAdam {
    fn new(len: usize, lr: f32, wd: f32) -> Self {
        FlatAdam {
            lr,
            b1: 0.9,
            b2: 0.999,
            eps: 1e-8,
            wd,
            pow1: 1.0,
            pow2: 1.0,
            m: vec![0.0; len],
            v: vec![0.0; len],
        }
    }

    fn step(&mut self, p: &mut [f32], g: &[f32]) -> Result<(), Error> {
        finite("gradient", g)?;
        self.pow1 *= self.b1;
        self.pow2 *= self.b2;
        let c1 = 1.0 - self.pow1;
        let c2 = 1.0 - self.pow2;
        let (lr, b1, b2, eps, wd) = (self.lr, self.b1, self.b2, self.eps, self.wd);
        for (((pv, &gv), mv), vv) in p.iter_mut().zip(g).zip(&mut self.m).zip(&mut self.v) {
            *mv = b1 * *mv + (1.0 - b1) * gv;
            *vv = b2 * *vv + (1.0 - b2) * gv * gv;
            if wd > 0.0 {
                *pv -= lr * wd * *pv;
            }
            *pv -= lr * (*mv / c1) / ((*vv / c2).sqrt() + eps);
        }
        finite("weights", p)
    }
}

fn clip_grad_slice(g: &mut [f32], max_norm: f32) -> Result<(), Error> {
    finite("gradient", g)?;
    if max_norm <= 0.0 {
        return Ok(());
    }
    let sq: f64 = g.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
    let norm = sq.sqrt();
    if norm > f64::from(max_norm) {
        let s = (f64::from(max_norm) / norm) as f32;
        for v in g.iter_mut() {
            *v *= s;
        }
    }
    Ok(())
}

fn shard_slice(batch: &[usize], s: usize) -> &[usize] {
    let n = batch.len();
    &batch[s * n / SHARDS..(s + 1) * n / SHARDS]
}

/// The read-only inputs of a training step: the level, the config, the
/// parameters and the dataset.
#[derive(Clone, Copy)]
struct StepCtx<'a> {
    lv: Level,
    c: &'a AttnTrainCfg,
    p: &'a AttnParams,
    d: &'a AttnData,
}

/// A step's per-shard gradients and per-thread work and input scratch.
struct StepBufs<'a> {
    shards: &'a mut [AttnParams],
    works: &'a mut [AttnWork],
    scratches: &'a mut [InputScratch],
}

/// Shard `s`'s samples (`slice`): zeroes `g`, then accumulates each sample's
/// gradient into it and its loss into `acc`, in sample order.
fn run_shard(
    x: StepCtx<'_>,
    (s, slice): (usize, &[usize]),
    step_seed: u64,
    (g, w, sc): (&mut AttnParams, &mut AttnWork, &mut InputScratch),
    acc: &mut AttnLoss,
) -> Result<(), Error> {
    g.data.fill(0.0);
    for (k_off, &idx) in slice.iter().enumerate() {
        let dseed = step_seed
            .wrapping_add((s as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
            .wrapping_add(k_off as u64);
        x.d.encode_sample(idx, sc)?;
        let l = model::loss_grad(
            x.lv,
            x.c,
            x.p,
            &sc.input,
            &x.d.target_ref(idx, Some(dseed)),
            w,
            g,
        )?;
        acc.add_assign(l);
    }
    Ok(())
}

/// One thread: every shard in turn through the first shard buffer, each
/// shard's gradient added into `grad` and each sample's loss into `total`.
fn step_serial(
    x: StepCtx<'_>,
    batch: &[usize],
    step_seed: u64,
    b: StepBufs<'_>,
    grad: &mut AttnParams,
    total: &mut AttnLoss,
) -> Result<(), Error> {
    let (g0, w0, sc0) = (&mut b.shards[0], &mut b.works[0], &mut b.scratches[0]);
    for s in 0..SHARDS {
        let slice = shard_slice(batch, s);
        if slice.is_empty() {
            continue;
        }
        run_shard(
            x,
            (s, slice),
            step_seed,
            (&mut *g0, &mut *w0, &mut *sc0),
            total,
        )?;
        k::axpy(x.lv, 1.0, &g0.data, &mut grad.data)?;
    }
    Ok(())
}

/// Several threads, each over a contiguous chunk of shards; the shards'
/// gradients and losses are then summed in shard order, and the first
/// shard's error in shard order is returned.
fn step_parallel(
    x: StepCtx<'_>,
    batch: &[usize],
    step_seed: u64,
    threads: usize,
    b: StepBufs<'_>,
    grad: &mut AttnParams,
    total: &mut AttnLoss,
) -> Result<(), Error> {
    let per = SHARDS.div_ceil(threads);
    let mut losses = vec![AttnLoss::default(); SHARDS];
    let mut errs: Vec<Option<Error>> = vec![None; SHARDS];
    std::thread::scope(|scope| {
        for (chunk_idx, ((((gs, ls), es), w), sc)) in b.shards[..SHARDS]
            .chunks_mut(per)
            .zip(losses.chunks_mut(per))
            .zip(errs.chunks_mut(per))
            .zip(b.works.iter_mut())
            .zip(b.scratches.iter_mut())
            .enumerate()
        {
            let base = chunk_idx * per;
            scope.spawn(move || {
                for ((off, g), (l_out, e_out)) in gs
                    .iter_mut()
                    .enumerate()
                    .zip(ls.iter_mut().zip(es.iter_mut()))
                {
                    let s = base + off;
                    let slice = shard_slice(batch, s);
                    if slice.is_empty() {
                        continue;
                    }
                    let mut loc = AttnLoss::default();
                    if let Err(err) =
                        run_shard(x, (s, slice), step_seed, (g, &mut *w, &mut *sc), &mut loc)
                    {
                        *e_out = Some(err);
                    }
                    *l_out = loc;
                }
            });
        }
    });
    for s in 0..SHARDS {
        if let Some(e) = errs[s] {
            return Err(e);
        }
        if shard_slice(batch, s).is_empty() {
            continue;
        }
        total.add_assign(losses[s]);
        k::axpy(x.lv, 1.0, &b.shards[s].data, &mut grad.data)?;
    }
    Ok(())
}

/// One training step over `batch`, averaging each active head over its own
/// non-empty samples so leaf or policy-gated samples never dilute gradients.
fn step_batch(
    x: StepCtx<'_>,
    batch: &[usize],
    step_seed: u64,
    threads: usize,
    b: StepBufs<'_>,
    grad: &mut AttnParams,
) -> Result<(AttnLoss, usize, usize), Error> {
    let threads = threads.clamp(1, SHARDS);
    let n = batch.len();
    if n == 0 {
        return Err(Error::Input("an empty batch"));
    }
    let cnt = |f: fn(&AttnData, &SampleTargets) -> bool| {
        batch.iter().filter(|&&i| f(x.d, &x.d.targets[i])).count()
    };
    let (n_val, n_pol) = (cnt(|_, t| t.value_len > 0), cnt(|_, t| t.policy_len > 0));
    let aux_n = if x.c.aux {
        [
            cnt(|_, t| t.place2_len > 0),
            cnt(|_, t| t.surv_len > 0),
            cnt(|_, t| t.lead4_len > 0),
            cnt(|d, t| d.opt_q_slice(t).1.iter().any(|&ok| ok)),
        ]
    } else {
        [n; 4]
    };
    let uniform = n_val == n && n_pol == n && aux_n.iter().all(|&c| c == n);
    let div = |w: f32, c: usize| if c > 0 { w / c as f32 } else { 0.0 };
    let c_eff = if uniform {
        *x.c
    } else {
        AttnTrainCfg {
            val_w: div(x.c.val_w, n_val),
            pol_w: div(x.c.pol_w, n_pol),
            aux_place2_w: div(x.c.aux_place2_w, aux_n[0]),
            aux_surv_w: div(x.c.aux_surv_w, aux_n[1]),
            aux_lead4_w: div(x.c.aux_lead4_w, aux_n[2]),
            aux_opt_q_w: div(x.c.aux_opt_q_w, aux_n[3]),
            ..*x.c
        }
    };
    let x = StepCtx { c: &c_eff, ..x };
    grad.data.fill(0.0);
    let mut total = AttnLoss::default();

    if threads <= 1 {
        step_serial(x, batch, step_seed, b, grad, &mut total)?;
    } else {
        step_parallel(x, batch, step_seed, threads, b, grad, &mut total)?;
    }

    if uniform {
        k::scale(x.lv, 1.0 / n as f32, &mut grad.data);
    }
    Ok((total, n_val, n_pol))
}

/// Trains `attn/1` for `s.epochs`, calling `on_epoch` after each epoch.
///
/// When `s.best_epoch` is enabled and `d.held` is non-empty, returns the
/// weights from the epoch with the lowest OOS score (`brier_all + 0.5 * pol_xe`).
pub fn fit(
    lv: Level,
    s: &AttnSettings,
    d: &AttnData,
    mut on_epoch: impl FnMut(&AttnEpoch),
) -> Result<AttnParams, Error> {
    s.cfg.model.validate().map_err(Error::Input)?;
    if s.batch == 0 {
        return Err(Error::Input("batch size must be positive"));
    }
    let mut p = AttnParams::init(s.cfg.model, s.seed);
    let threads = s.threads.clamp(1, SHARDS);
    let n_shards = if threads <= 1 { 1 } else { SHARDS };
    let mut shards: Vec<AttnParams> = (0..n_shards)
        .map(|_| AttnParams::zeros(s.cfg.model))
        .collect();
    let mut works: Vec<AttnWork> = (0..threads).map(|_| AttnWork::default()).collect();
    let mut scratches: Vec<InputScratch> = (0..threads).map(|_| InputScratch::default()).collect();
    let mut grad = AttnParams::zeros(s.cfg.model);
    let mut opt = FlatAdam::new(p.data.len(), s.lr, s.weight_decay);
    let mut order = d.train.clone();
    let mut step_idx = 0u64;

    let track_best = s.best_epoch && !d.held.is_empty();
    let pol_active = s.policy != Policy::None && s.cfg.pol_w > 0.0;
    let mut best_score = f64::INFINITY;
    let mut best_params: Option<AttnParams> = None;

    for epoch in 0..s.epochs {
        shuffle(&mut order, s.seed, epoch);
        opt.lr = s.lr_decay.lr(s.lr, epoch, s.epochs);
        let mut tr_val = 0.0f64;
        let mut tr_pol = 0.0f64;
        let mut tr_n_val = 0usize;
        let mut tr_n_pol = 0usize;

        for chunk in order.chunks(s.batch) {
            step_idx += 1;
            let step_seed = s
                .seed
                .wrapping_add(step_idx.wrapping_mul(0xbf58_476d_1ce4_e5b9));
            let x = StepCtx {
                lv,
                c: &s.cfg,
                p: &p,
                d,
            };
            let b = StepBufs {
                shards: &mut shards,
                works: &mut works,
                scratches: &mut scratches,
            };
            let (bl, n_val, n_pol) = step_batch(x, chunk, step_seed, threads, b, &mut grad)?;
            clip_grad_slice(&mut grad.data, s.grad_clip)?;
            opt.step(&mut p.data, &grad.data)?;
            p.clamp_latents();
            tr_val += f64::from(bl.value);
            tr_pol += f64::from(bl.policy);
            tr_n_val += n_val;
            tr_n_pol += n_pol;
        }

        let eval = evaluate_with_work(lv, &p, d, &d.held, threads, &mut works, &mut scratches)?;
        let mut is_best = false;
        if track_best {
            let score = oos_score(&eval, pol_active);
            if score < best_score {
                best_score = score;
                best_params = Some(p.clone());
                is_best = true;
            }
        }
        let ep = AttnEpoch {
            epoch: epoch + 1,
            lr: opt.lr,
            train_val: tr_val / tr_n_val.max(1) as f64,
            train_pol: tr_pol / tr_n_pol.max(1) as f64,
            eval,
            best: is_best,
        };
        on_epoch(&ep);
    }

    Ok(best_params.unwrap_or(p))
}

/// Exports `p` to a `gxnet/2` `attn/1` file and runs the held-out agreement
/// report, evaluating `d.held` across `threads`.
pub fn report_parallel(
    lv: Level,
    d: &AttnData,
    p: &AttnParams,
    name: &str,
    threads: usize,
) -> Result<AttnReport, Error> {
    let file = quant::export(p, name, d.seats, d.facts.is_some())?;
    let loaded = quant::load(&file, lv)?;
    let obs: Vec<_> = d.agree_obs.iter().map(Owned::obs).collect();
    let agree = quant::agreement(lv, p, loaded.as_ref(), &obs)?;
    let eval = evaluate_parallel(lv, p, d, &d.held, threads)?;
    Ok(AttnReport { file, agree, eval })
}

/// Exports `p` to a `gxnet/2` `attn/1` file and runs the held-out agreement report.
pub fn report(lv: Level, d: &AttnData, p: &AttnParams, name: &str) -> Result<AttnReport, Error> {
    report_parallel(lv, d, p, name, 1)
}
