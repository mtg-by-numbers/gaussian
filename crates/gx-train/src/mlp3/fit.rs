//! Deterministic 64-shard training loop (float + QAT), parallel OOS evaluation,
//! best-epoch selection, and export report for `mlp/3`.

use std::ops::Range;
use std::sync::RwLock;

use gx_infer::kit::Owned;
use gx_infer::model::{Model, Obs, Out, POT, Scratch};
use gx_simd::Level;
use gx_simd::f32::{self as k, AdamCfg, adam_step};

use crate::Error;
use crate::attn::data::AttnData;
use crate::attn::fit::{AttnSettings, EvalMetrics};
use crate::batch::SHARDS;
use crate::batch::barrier::ActiveRows;
use crate::export::Agreement;
use crate::finite;
use crate::fit::{LrDecay, Policy, Value, shuffle};
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::batched::{BatchWork, forward_batch};
use crate::mlp3::bwd::loss_grad;
use crate::mlp3::export::{export_gxnet2, load};
use crate::mlp3::fwd::{Mlp3Loss, Mlp3Work, forward};
use crate::mlp3::input::{Mlp3Input, Mlp3InputScratch, Mlp3Target, encode_data_sample};
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;
use crate::mlp3::step::{
    Mlp3Touched, ShardSlot, check_ranges_finite, refresh_quant_slot, run_par_step, run_serial_step,
};

/// All hyperparameters for an `mlp/3` training run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mlp3Settings {
    pub seed: u64,
    pub epochs: u32,
    /// First `float_epochs` train in `f32`; remaining epochs train through QAT.
    pub float_epochs: u32,
    pub batch: usize,
    pub lr: f32,
    pub lr_decay: LrDecay,
    pub grad_clip: f32,
    pub weight_decay: f32,
    pub holdout: f64,
    pub stride: usize,
    pub best_epoch: bool,
    pub threads: usize,
    pub agree: usize,
    pub value: Option<Value>,
    pub policy: Policy,
    pub cand_mask: bool,
    pub cfg: Mlp3TrainCfg,
}

impl Mlp3Settings {
    /// Effective per-seat value target (`self.value`, else derived from `cfg.val_mix`).
    pub fn resolved_value(&self) -> Value {
        self.value
            .unwrap_or_else(|| Value::from_root_mix(self.cfg.val_mix))
    }

    /// Converts data-ingestion fields into [`AttnSettings`] for [`AttnData`] loaders.
    pub fn to_attn_settings(&self) -> AttnSettings {
        let mut s = AttnSettings::default();
        (s.seed, s.epochs, s.batch, s.lr, s.lr_decay) =
            (self.seed, self.epochs, self.batch, self.lr, self.lr_decay);
        (s.grad_clip, s.weight_decay, s.holdout, s.stride) =
            (self.grad_clip, self.weight_decay, self.holdout, self.stride);
        (s.best_epoch, s.threads, s.agree, s.value) =
            (self.best_epoch, self.threads, self.agree, self.value);
        (s.policy, s.cand_mask, s.cfg.val_mix) = (self.policy, self.cand_mask, self.cfg.val_mix);
        s
    }
}

impl Default for Mlp3Settings {
    fn default() -> Self {
        Mlp3Settings {
            seed: 1,
            epochs: 8,
            float_epochs: 4,
            batch: 256,
            lr: 1e-3,
            lr_decay: LrDecay::Cosine,
            grad_clip: 1.0,
            weight_decay: 1e-2,
            holdout: 0.1,
            stride: 1,
            best_epoch: true,
            threads: 1,
            agree: 1_000,
            value: None,
            policy: Policy::Visits,
            cand_mask: true,
            cfg: Mlp3TrainCfg::default(),
        }
    }
}

/// One epoch's training and held-out summary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mlp3Epoch {
    pub epoch: u32,
    pub quant: bool,
    pub lr: f32,
    pub train_val: f64,
    pub train_pol: f64,
    pub eval: EvalMetrics,
    pub best: bool,
}

/// Final `gxnet/2` export bytes, float-vs-i8 agreement, and held-out metrics.
#[derive(Clone, Debug)]
pub struct Mlp3Report {
    pub file: Vec<u8>,
    pub agree: Agreement,
    pub eval: EvalMetrics,
}

fn first_max<T: PartialOrd + Copy>(x: &[T], mask: &[bool]) -> usize {
    let ok = |i: usize| mask.is_empty() || mask[i];
    let best = (0..x.len()).fold(usize::MAX, |b, i| {
        if ok(i) && (b == usize::MAX || x[i] > x[b]) {
            i
        } else {
            b
        }
    });
    best.min(x.len().saturating_sub(1))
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
    brier_early: f64,
    pol_xe: f64,
    pol_top1: u64,
    q_regret: f64,
    val_n: u64,
    early_n: u64,
    pol_n: u64,
    q_n: u64,
}

impl EvalAccum {
    fn add(&mut self, o: EvalAccum) {
        self.brier_sum += o.brier_sum;
        self.brier_early += o.brier_early;
        (self.pol_xe, self.pol_top1) = (self.pol_xe + o.pol_xe, self.pol_top1 + o.pol_top1);
        (self.q_regret, self.val_n) = (self.q_regret + o.q_regret, self.val_n + o.val_n);
        (self.early_n, self.pol_n) = (self.early_n + o.early_n, self.pol_n + o.pol_n);
        self.q_n += o.q_n;
    }

    fn finish(self) -> EvalMetrics {
        EvalMetrics {
            brier_all: self.brier_sum / self.val_n.max(1) as f64,
            brier_t1_12: self.brier_early / self.early_n.max(1) as f64,
            pol_xe: self.pol_xe / self.pol_n.max(1) as f64,
            pol_top1: 100.0 * self.pol_top1 as f64 / self.pol_n.max(1) as f64,
            q_regret_pp: 100.0 * self.q_regret / self.q_n.max(1) as f64,
            val_samples: self.val_n,
            t1_12_samples: self.early_n,
            pol_samples: self.pol_n,
            q_samples: self.q_n,
        }
    }
}

const EVAL_CHUNK: usize = 16;

#[derive(Clone, Default)]
pub(crate) struct Worker {
    bw: BatchWork,
    sc: Mlp3InputScratch,
    inputs: Vec<Mlp3Input>,
}

fn shard_slice(batch: &[usize], s: usize) -> &[usize] {
    let n = batch.len();
    &batch[s * n / SHARDS..(s + 1) * n / SHARDS]
}

/// Runs `f(shard_idx, slice, slot, worker)` over all non-empty shards across
/// `th` threads and returns the first error in shard order.
fn run_shards_par<S: Send>(
    batch: &[usize],
    th: usize,
    slots: &mut [S],
    workers: &mut [Worker],
    f: impl Fn(&[usize], &mut S, &mut Worker) -> Result<(), Error> + Sync,
) -> Result<(), Error> {
    let per = SHARDS.div_ceil(th);
    let mut errs: Vec<Option<Error>> = vec![None; SHARDS];
    std::thread::scope(|scope| {
        let it = slots[..SHARDS]
            .chunks_mut(per)
            .zip(errs.chunks_mut(per))
            .zip(workers.iter_mut());
        for (ci, ((ss, es), wk)) in it.enumerate() {
            let (base, f) = (ci * per, &f);
            scope.spawn(move || {
                for (off, (slot, eo)) in ss.iter_mut().zip(es.iter_mut()).enumerate() {
                    let sl = shard_slice(batch, base + off);
                    if !sl.is_empty()
                        && let Err(err) = f(sl, slot, wk)
                    {
                        *eo = Some(err);
                        break;
                    }
                }
            });
        }
    });
    errs.into_iter().flatten().next().map_or(Ok(()), Err)
}

fn eval_chunk(
    lv: Level,
    c: &Mlp3TrainCfg,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (d, chunk): (&AttnData, &[usize]),
    wk: &mut Worker,
    a: &mut EvalAccum,
) -> Result<(), Error> {
    let keyed = p.layout.cfg.keyed();
    wk.inputs
        .resize_with(wk.inputs.len().max(chunk.len()), Mlp3Input::default);
    let mut targets = Vec::with_capacity(chunk.len());
    for (dst, &idx) in wk.inputs[..chunk.len()].iter_mut().zip(chunk) {
        core::mem::swap(&mut wk.sc.input, dst);
        let r = encode_data_sample(d, idx, keyed, &mut wk.sc);
        core::mem::swap(&mut wk.sc.input, dst);
        r?;
        let st = &d.targets[idx];
        let (policy, policy_mask) = (d.policy_slice(st), d.policy_mask_slice(st));
        let t = Mlp3Target {
            value: st.value(),
            policy,
            policy_mask,
        };
        targets.push(t);
    }
    let xs = &wk.inputs[..chunk.len()];
    forward_batch(lv, c, (p, q), (xs, &targets), &mut wk.bw)?;
    for (i, &idx) in chunk.iter().enumerate() {
        let (x, st) = (&xs[i], &d.targets[idx]);
        let (loss, vp, pl) = wk.bw.sample_out(i);
        let out = st.outcome();
        if out.len() == x.seats && x.seats > 0 {
            let sq = |(&pr, &ob): (&f32, &f32)| (f64::from(pr) - f64::from(ob)).powi(2);
            let b: f64 = vp.iter().zip(out).map(sq).sum();
            (a.brier_sum, a.val_n) = (a.brier_sum + b, a.val_n + 1);
            if (1..=12).contains(&st.turn) {
                (a.brier_early, a.early_n) = (a.brier_early + b, a.early_n + 1);
            }
        }
        let (policy, mask) = (targets[i].policy, targets[i].policy_mask);
        if x.opts >= 2 && policy.len() == x.opts {
            (a.pol_xe, a.pol_n) = (a.pol_xe + f64::from(loss.policy), a.pol_n + 1);
            let pa = first_max(&pl[..x.opts], mask);
            a.pol_top1 += u64::from(pa == first_max(&policy[..x.opts], mask));
            let (oq, om) = d.opt_q_slice(st);
            if oq.len() == x.opts && om.len() == x.opts && om[pa] {
                let it = oq.iter().zip(om).filter_map(|(&v, &ok)| ok.then_some(v));
                if let Some(bq) = it.reduce(f32::max) {
                    (a.q_regret, a.q_n) =
                        (a.q_regret + f64::from((bq - oq[pa]).max(0.0)), a.q_n + 1);
                }
            }
        }
    }
    Ok(())
}

fn eval_slice(
    lv: Level,
    c: &Mlp3TrainCfg,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (d, indices): (&AttnData, &[usize]),
    wk: &mut Worker,
) -> Result<EvalAccum, Error> {
    let mut a = EvalAccum::default();
    for chunk in indices.chunks(EVAL_CHUNK) {
        eval_chunk(lv, c, (p, q), (d, chunk), wk, &mut a)?;
    }
    Ok(a)
}

fn evaluate_with_work(
    lv: Level,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (d, indices): (&AttnData, &[usize]),
    threads: usize,
    workers: &mut [Worker],
) -> Result<EvalMetrics, Error> {
    if indices.is_empty() {
        return Ok(EvalMetrics::default());
    }
    let c = Mlp3TrainCfg {
        model: p.layout.cfg,
        val_smooth: 0.0,
        quant: q.is_some(),
        ..Mlp3TrainCfg::default()
    };
    let th = threads.clamp(1, SHARDS).min(workers.len());
    let mut total = EvalAccum::default();
    if th <= 1 {
        for s in 0..SHARDS {
            let sl = shard_slice(indices, s);
            if !sl.is_empty() {
                total.add(eval_slice(lv, &c, (p, q), (d, sl), &mut workers[0])?);
            }
        }
    } else {
        let mut accums = vec![EvalAccum::default(); SHARDS];
        run_shards_par(indices, th, &mut accums, workers, |sl, slot, wk| {
            *slot = eval_slice(lv, &c, (p, q), (d, sl), wk)?;
            Ok(())
        })?;
        accums.into_iter().for_each(|a| total.add(a));
    }
    Ok(total.finish())
}

/// Deterministic 64-shard parallel OOS evaluation for `mlp/3`.
pub fn evaluate_parallel(
    lv: Level,
    (p, q): (&Mlp3Params, Option<&Mlp3Quant>),
    (d, indices): (&AttnData, &[usize]),
    threads: usize,
) -> Result<EvalMetrics, Error> {
    let t = threads.clamp(1, SHARDS);
    let mut workers = vec![Worker::default(); t];
    evaluate_with_work(lv, (p, q), (d, indices), t, &mut workers)
}

#[derive(Clone, Copy)]
pub(crate) struct StepCtx<'a> {
    pub(crate) lv: Level,
    pub(crate) c: Mlp3TrainCfg,
    pub(crate) p: &'a Mlp3Params,
    pub(crate) q: Option<&'a Mlp3Quant>,
    pub(crate) d: &'a AttnData,
}

pub(crate) fn run_shard(
    x: StepCtx<'_>,
    slice: &[usize],
    g: &mut Mlp3Params,
    touched: &mut Mlp3Touched,
    wk: &mut Worker,
) -> Result<Mlp3Loss, Error> {
    let (mut acc, l) = (Mlp3Loss::default(), x.p.layout);
    let keyed = l.cfg.keyed();
    g.data[..l.dense_len].fill(0.0);
    touched.clear_tables(g);
    for &idx in slice {
        encode_data_sample(x.d, idx, keyed, &mut wk.sc)?;
        if keyed {
            touched.note(l, &wk.sc.input);
        }
        let st = &x.d.targets[idx];
        let t = Mlp3Target {
            value: st.value(),
            policy: x.d.policy_slice(st),
            policy_mask: x.d.policy_mask_slice(st),
        };
        acc.add_assign(loss_grad(
            x.lv,
            &x.c,
            (x.p, x.q),
            (&wk.sc.input, &t),
            &mut wk.bw.w,
            g,
        )?);
    }
    if keyed {
        touched.finish();
    }
    Ok(acc)
}

fn step_batch(
    mut x: StepCtx<'_>,
    batch: &[usize],
    th: usize,
    st: &mut FitState,
) -> Result<(Mlp3Loss, usize, usize), Error> {
    let n = batch.len();
    if n == 0 {
        return Err(Error::Input("an empty batch"));
    }
    let n_val = batch
        .iter()
        .filter(|&&i| x.d.targets[i].value_len > 0)
        .count();
    let n_pol = batch
        .iter()
        .filter(|&&i| x.d.targets[i].policy_len > 0)
        .count();
    let uniform = n_val == n && n_pol == n;
    if !uniform {
        let div = |w: f32, c: usize| if c > 0 { w / c as f32 } else { 0.0 };
        (x.c.val_w, x.c.pol_w) = (div(x.c.val_w, n_val), div(x.c.pol_w, n_pol));
    }
    let (inv, dst) = (
        1.0 / n as f32,
        (&mut st.grad, &mut st.grad_touched, &mut st.active),
    );
    for r in dst.1.drain(..) {
        dst.0.data[r].fill(0.0);
    }
    let total = if th <= 1 {
        run_serial_step(
            x,
            batch,
            (uniform, inv),
            (&st.shards[0], &mut st.workers[0]),
            dst,
        )?
    } else {
        run_par_step(
            x,
            batch,
            (th, uniform, inv),
            (&st.shards, &mut st.workers),
            dst,
        )?
    };
    Ok((total, n_val, n_pol))
}

fn clip_grad(
    lv: Level,
    g: &mut [f32],
    dense_len: usize,
    touched: &[Range<usize>],
    max_norm: f32,
) -> Result<(), Error> {
    finite("gradient", &g[..dense_len])?;
    check_ranges_finite("gradient", g, touched)?;
    if max_norm <= 0.0 {
        return Ok(());
    }
    let sq_slice = |xs: &[f32]| xs.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
    let sq =
        sq_slice(&g[..dense_len]) + touched.iter().map(|r| sq_slice(&g[r.clone()])).sum::<f64>();
    let norm = sq.sqrt();
    if norm > f64::from(max_norm) {
        let cs = (f64::from(max_norm) / norm) as f32;
        k::scale(lv, cs, &mut g[..dense_len]);
        for r in touched {
            k::scale(lv, cs, &mut g[r.clone()]);
        }
    }
    Ok(())
}

struct FitState {
    shards: Vec<RwLock<ShardSlot>>,
    workers: Vec<Worker>,
    grad: Mlp3Params,
    grad_touched: Vec<Range<usize>>,
    active: ActiveRows,
    quant: Option<Mlp3Quant>,
    m: Vec<f32>,
    v: Vec<f32>,
    pow1: f32,
    pow2: f32,
}

fn run_epoch(
    lv: Level,
    s: &Mlp3Settings,
    (d, order): (&AttnData, &[usize]),
    (quant, lr, th): (bool, f32, usize),
    p: &mut Mlp3Params,
    st: &mut FitState,
) -> Result<(f64, f64), Error> {
    let (mut tv, mut tp, mut nv, mut np, dense_len) =
        (0.0f64, 0.0f64, 0usize, 0usize, p.layout.dense_len);
    let cfg = Mlp3TrainCfg { quant, ..s.cfg };
    for chunk in order.chunks(s.batch) {
        let mut q_slot = st.quant.take();
        if quant {
            refresh_quant_slot(lv, &mut q_slot, p, &st.active)?;
        }
        let ctx = StepCtx {
            lv,
            c: cfg,
            p,
            q: if quant { q_slot.as_ref() } else { None },
            d,
        };
        let res = step_batch(ctx, chunk, th, st);
        st.quant = q_slot;
        let (bl, bv, bp) = res?;
        clip_grad(
            lv,
            &mut st.grad.data,
            dense_len,
            &st.grad_touched,
            s.grad_clip,
        )?;
        (st.pow1, st.pow2) = (st.pow1 * 0.9, st.pow2 * 0.999);
        let ac = AdamCfg {
            lr,
            b1: 0.9,
            b2: 0.999,
            c1: 1.0 - st.pow1,
            c2: 1.0 - st.pow2,
            eps: 1e-8,
            wd: s.weight_decay,
        };
        adam_step(
            lv,
            &mut p.data[..dense_len],
            &st.grad.data[..dense_len],
            &mut st.m[..dense_len],
            &mut st.v[..dense_len],
            ac,
        )?;
        finite("weights", &p.data[..dense_len])?;
        for r in &st.active.active {
            adam_step(
                lv,
                &mut p.data[r.clone()],
                &st.grad.data[r.clone()],
                &mut st.m[r.clone()],
                &mut st.v[r.clone()],
                ac,
            )?;
        }
        check_ranges_finite("weights", &p.data, &st.active.active)?;
        p.zero_rows2_untrained(s.cfg.without_facts);
        (tv, tp) = (tv + f64::from(bl.value), tp + f64::from(bl.policy));
        (nv, np) = (nv + bv, np + bp);
    }
    Ok((tv / nv.max(1) as f64, tp / np.max(1) as f64))
}

/// Trains `mlp/3` starting from `p` (bit-identical across thread counts).
pub fn fit_from(
    lv: Level,
    s: &Mlp3Settings,
    d: &AttnData,
    mut p: Mlp3Params,
    mut on_epoch: impl FnMut(&Mlp3Epoch),
) -> Result<Mlp3Params, Error> {
    if s.batch == 0 || d.train.is_empty() {
        return Err(Error::Input(
            "mlp/3 fit needs positive batch and non-empty train split",
        ));
    }
    p.zero_rows2_untrained(s.cfg.without_facts);
    let (th, l) = (s.threads.clamp(1, SHARDS), p.layout);
    let n_sh = if th <= 1 { 1 } else { SHARDS };
    let shards = (0..n_sh)
        .map(|_| {
            Ok(RwLock::new(ShardSlot {
                g: Mlp3Params::zeros(l.cfg)?,
                touched: Mlp3Touched::default(),
                loss: Mlp3Loss::default(),
                err: None,
            }))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let active = ActiveRows::from_parts(
        l.dense_len,
        [l.card_table.off, l.opt_table.off],
        [
            (l.cfg.cards as usize, l.cfg.d_obj),
            (l.cfg.opts as usize, l.cfg.d_opt),
        ],
        &p.data,
    );
    let mut st = FitState {
        shards,
        workers: vec![Worker::default(); th],
        grad: Mlp3Params::zeros(l.cfg)?,
        grad_touched: Vec::new(),
        active,
        quant: None,
        m: vec![0.0; p.data.len()],
        v: vec![0.0; p.data.len()],
        pow1: 1.0,
        pow2: 1.0,
    };
    let mut order = d.train.clone();
    let track_best = s.best_epoch && !d.held.is_empty();
    let pol_active = s.policy != Policy::None && s.cfg.pol_w > 0.0;
    let (mut best_score, mut best_params) = (f64::INFINITY, None);
    for epoch in 0..s.epochs {
        shuffle(&mut order, s.seed, epoch);
        let (quant, lr) = (
            epoch >= s.float_epochs,
            s.lr_decay.lr(s.lr, epoch, s.epochs),
        );
        let (train_val, train_pol) =
            run_epoch(lv, s, (d, &order), (quant, lr, th), &mut p, &mut st)?;
        if quant {
            refresh_quant_slot(lv, &mut st.quant, &p, &st.active)?;
        }
        let q_ev = if quant { st.quant.as_ref() } else { None };
        let eval = evaluate_with_work(lv, (&p, q_ev), (d, &d.held), th, &mut st.workers)?;
        let mut best = false;
        if track_best {
            let score = oos_score(&eval, pol_active);
            if score < best_score {
                (best_score, best_params, best) = (score, Some(p.clone()), true);
            }
        }
        on_epoch(&Mlp3Epoch {
            epoch: epoch + 1,
            quant,
            lr,
            train_val,
            train_pol,
            eval,
            best,
        });
    }
    Ok(best_params.unwrap_or(p))
}

/// Initializes `mlp/3` from `s.seed` and runs [`fit_from`].
pub fn fit(
    lv: Level,
    s: &Mlp3Settings,
    d: &AttnData,
    on_epoch: impl FnMut(&Mlp3Epoch),
) -> Result<Mlp3Params, Error> {
    fit_from(lv, s, d, Mlp3Params::init(s.cfg.model, s.seed)?, on_epoch)
}

/// Float-vs-integer agreement over `xs` (`facts = None`).
pub fn agreement(
    lv: Level,
    p: &Mlp3Params,
    m: &dyn Model,
    xs: &[Obs<'_>],
) -> Result<Agreement, Error> {
    let info = m.info();
    let (seats, pol, keyed) = (info.heads[0].len, info.offset(1), p.layout.cfg.keyed());
    let (mut sc, mut cells, mut w) = (
        Scratch::new(info),
        vec![0i32; info.out_cells()],
        Mlp3Work::default(),
    );
    let c = Mlp3TrainCfg {
        model: p.layout.cfg,
        val_smooth: 0.0,
        ..Mlp3TrainCfg::default()
    };
    let (mut a, mut sum) = (Agreement::default(), 0.0f64);
    for x in xs {
        let inp = Mlp3Input::new(x, usize::from(seats), None, keyed)?;
        forward(lv, &c, (p, None), (&inp, &Mlp3Target::default()), &mut w)?;
        finite("shares", &w.val_probs)?;
        m.eval(x, info.all(), &mut sc, &mut Out { cells: &mut cells })
            .map_err(|_| Error::Input("the integer mlp/3 net refused an observation"))?;
        for (&f, &v) in w.val_probs.iter().zip(&cells) {
            let diff = (f64::from(f) * f64::from(POT) - f64::from(v)).abs();
            a.share_max = a.share_max.max(diff);
            sum += diff;
            a.shares += 1;
        }
        let n = usize::from(x.n);
        if n > 0 {
            a.decisions += 1;
            let same = first_max(&w.pol_logits[..n], &[]) == first_max(&cells[pol..pol + n], &[]);
            a.argmax_same += u32::from(same);
        }
        a.observations += 1;
    }
    a.share_mean = sum / f64::from(a.shares.max(1));
    Ok(a)
}

/// Exports `p` to `gxnet/2`, computes held-out metrics, and checks float-vs-i8 agreement.
pub fn report(
    lv: Level,
    d: &AttnData,
    p: &Mlp3Params,
    without_facts: bool,
    name: &str,
    threads: usize,
) -> Result<Mlp3Report, Error> {
    let file = export_gxnet2(p, name, d.seats, without_facts)?;
    let loaded = load(&file, lv)?;
    let obs: Vec<_> = d.agree_obs.iter().map(Owned::obs).collect();
    let agree = agreement(lv, p, loaded.as_ref(), &obs)?;
    let q = Mlp3Quant::new(p)?;
    let eval = evaluate_parallel(lv, (p, Some(&q)), (d, &d.held), threads)?;
    Ok(Mlp3Report { file, agree, eval })
}
