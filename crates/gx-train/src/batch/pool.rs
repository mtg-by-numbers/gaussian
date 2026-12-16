//! Persistent scoped worker pool handle for `fit`: coordinates tapered
//! super-batched gradient steps, parallel L2-hot `Adam::step`, in-place `Quant`
//! refreshes, and parallel held-out evaluation / `--checks`.

use super::SHARDS;
use super::barrier::{
    ActiveRows, EvalAcc, SyncBarrier, check_shard, eval_serial, partition_aligned, refresh_quant,
    shard_bounds,
};
use super::pool_exec::{
    AdamChunk, QLayerSlot, ShardSlot, Shared, StepMeta, Task, TaskKind, execute_task,
    run_super_group, worker_loop,
};
use crate::fit::{Data, Eval};
use crate::net::{Config, Loss, Work};
use crate::optim::{self, Adam, Optim};
use crate::param::Params;
use crate::{Error, finite};
use gx_infer::mlp::Dims;
use gx_simd::Level;
use gx_simd::f32 as k;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};

/// Computes `(c_eff, uniform_heads, n_val, n_pol)` for a batch of `indices`.
fn effective_config(c: &Config, d: &Data, indices: &[usize]) -> (Config, bool, usize, usize) {
    let n = indices.len();
    let n_val = indices.iter().filter(|&&i| !d.value[i].is_empty()).count();
    let n_pol = indices.iter().filter(|&&i| !d.policy[i].is_empty()).count();
    let uniform_heads = n_val == n && n_pol == n;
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
    (c_eff, uniform_heads, n_val, n_pol)
}

/// Checks finiteness of `loss`, dense gradients, and touched table ranges.
fn check_grad_finite(
    loss: Loss,
    grad: &Params,
    dense_len: usize,
    touched: &[Range<usize>],
) -> Result<(), Error> {
    finite("loss", &[loss.value, loss.policy])?;
    finite("gradient", &grad.data[..dense_len])?;
    for r in touched {
        if let Err(Error::NonFinite { what, index }) = finite("gradient", &grad.data[r.clone()]) {
            return Err(Error::NonFinite {
                what,
                index: r.start + index,
            });
        }
    }
    Ok(())
}

/// Handle to the persistent fit worker pool (or a zero-overhead super-batched
/// serial runner when `threads <= 1`).
pub(crate) struct FitPool<'a> {
    sh: &'a Shared<'a>,
    grad: Params,
    grad_touched: Vec<Range<usize>>,
    active: ActiveRows,
    serial_slots: Option<(Vec<ShardSlot>, Work)>,
}

impl<'a> FitPool<'a> {
    pub(crate) fn params_clone(&self) -> Params {
        self.sh.params.read().expect("params read").clone()
    }

    fn apply_optim(&self, p: &mut Params, opt: &mut Adam) -> Result<(), Error> {
        if self.active.keyed {
            let dense = self.active.dense_len;
            opt.step_ranges(self.sh.lv, p, &self.grad, dense, &self.active.active)
        } else {
            opt.step(self.sh.lv, p, &self.grad)
        }
    }

    pub(crate) fn step_batch(
        &mut self,
        c: &Config,
        indices: &[usize],
        grad_clip: f32,
        opt: &mut Adam,
    ) -> Result<(Loss, usize, usize), Error> {
        if indices.is_empty() {
            return Err(Error::Input("an empty batch"));
        }
        let (c_eff, uniform_heads, n_val, n_pol) = effective_config(c, self.sh.d, indices);
        let inv = 1.0 / indices.len() as f32;
        if self.sh.threads <= 1 {
            if c_eff.quant {
                let p = self.sh.params.read().expect("params read");
                let mut q = self.sh.quant.write().expect("quant write");
                refresh_quant(self.sh.lv, &mut q, &p, false, self.active.table_rows())?;
            }
            let loss = self.grad_serial(&c_eff, indices, uniform_heads, inv)?;
            if grad_clip > 0.0 {
                optim::clip_grad(&mut self.grad, grad_clip)?;
            }
            let mut p = self.sh.params.write().expect("params write");
            self.apply_optim(&mut p, opt)?;
            return Ok((loss, n_val, n_pol));
        }
        let loss = self.step_parallel(&c_eff, indices, uniform_heads, inv, grad_clip, opt)?;
        Ok((loss, n_val, n_pol))
    }

    fn grad_serial(
        &mut self,
        c_eff: &Config,
        indices: &[usize],
        uniform_heads: bool,
        inv: f32,
    ) -> Result<Loss, Error> {
        let p = self.sh.params.read().expect("params read");
        let q_guard = self.sh.quant.read().expect("quant read");
        let pq = (&*p, if c_eff.quant { q_guard.as_ref() } else { None });
        let dense_len = self.sh.dense_len;
        self.grad.data[..dense_len].fill(0.0);
        for r in self.grad_touched.drain(..) {
            self.grad.data[r].fill(0.0);
        }
        let (slots, work) = self.serial_slots.as_mut().expect("serial slots");
        let (mut loss, mut samples, mut s0) = (Loss::default(), Vec::new(), 0usize);
        while s0 < SHARDS {
            let s1 = (s0 + 4).min(SHARDS);
            let mut refs: Vec<&mut ShardSlot> = slots[..s1 - s0].iter_mut().collect();
            run_super_group(
                self.sh.lv,
                c_eff,
                pq,
                (self.sh.d, indices, s0..s1),
                &mut refs,
                work,
                &mut samples,
            );
            for (k_i, s) in (s0..s1).enumerate() {
                if let Some(e) = slots[k_i].err {
                    return Err(e);
                }
                if shard_bounds(indices.len(), s).is_empty() {
                    continue;
                }
                loss.value += slots[k_i].loss.value;
                loss.policy += slots[k_i].loss.policy;
                slots[k_i]
                    .touched
                    .reduce(self.sh.lv, &slots[k_i].g, &mut self.grad)?;
                for rng in slots[k_i].touched.ranges() {
                    self.grad_touched.push(rng.clone());
                    self.active.note_range(rng);
                }
            }
            s0 = s1;
        }
        if self.active.keyed {
            self.grad_touched.sort_unstable_by_key(|r| r.start);
            self.grad_touched.dedup();
        }
        if uniform_heads {
            k::scale(self.sh.lv, inv, &mut self.grad.data[..dense_len]);
            for r in &self.grad_touched {
                k::scale(self.sh.lv, inv, &mut self.grad.data[r.clone()]);
            }
            loss.value *= inv;
            loss.policy *= inv;
        }
        check_grad_finite(loss, &self.grad, dense_len, &self.grad_touched)?;
        Ok(loss)
    }

    fn prepare_quant_parallel(&mut self, c_eff: &Config) -> Result<bool, Error> {
        if !c_eff.quant {
            return Ok(false);
        }
        let p = self.sh.params.read().expect("params read");
        let mut q_guard = self.sh.quant.write().expect("quant write");
        let use_serial = q_guard.as_ref().is_none_or(|q| q.deq.dims != p.dims) || self.active.keyed;
        if use_serial {
            refresh_quant(
                self.sh.lv,
                &mut q_guard,
                &p,
                false,
                self.active.table_rows(),
            )?;
            return Ok(false);
        }
        let q = q_guard.as_mut().expect("quant checked above");
        for (i, layer) in q.layers.drain(..).enumerate() {
            let mut qs = self.sh.q_slots[i].write().expect("q_slot write");
            qs.ql = Some(layer);
            qs.err = None;
        }
        self.sh.next_q.store(0, Ordering::Relaxed);
        Ok(true)
    }

    fn copy_table_grads(&mut self, meta: &StepMeta, check_finite: bool) -> Result<(), Error> {
        if !self.active.keyed {
            return Ok(());
        }
        for r in self.grad_touched.drain(..) {
            self.grad.data[r].fill(0.0);
        }
        for r in &meta.grad_touched {
            self.grad.data[r.clone()].copy_from_slice(&meta.grad_tables.data[r.clone()]);
            if check_finite
                && let Err(Error::NonFinite { what, index }) =
                    finite("gradient", &self.grad.data[r.clone()])
            {
                return Err(Error::NonFinite {
                    what,
                    index: r.start + index,
                });
            }
            self.grad_touched.push(r.clone());
            self.active.note_range(r);
        }
        Ok(())
    }

    fn check_fallback_meta(&mut self, meta: &StepMeta) -> Result<(), Error> {
        let (mut bad_g, mut bad_sq) = (false, false);
        for (t, range) in self.sh.dense_ranges.iter().enumerate() {
            let ac = self.sh.adam_chunks[t].read().expect("chunk read");
            bad_g |= ac.bad_g;
            bad_sq |= ac.bad_sq;
            self.grad.data[range.clone()].copy_from_slice(&ac.g);
        }
        if bad_g {
            finite("gradient", &self.grad.data[..self.sh.dense_len])?;
        }
        self.copy_table_grads(meta, true)?;
        if bad_sq {
            let index = self.grad.data[..self.sh.dense_len]
                .iter()
                .position(|&v| !(v * v).is_finite())
                .unwrap_or(0);
            return Err(Error::NonFinite {
                what: "gradient squared",
                index,
            });
        }
        if !self.active.keyed {
            return Ok(());
        }
        for r in &meta.grad_touched {
            if let Some(index) = self.grad.data[r.clone()]
                .iter()
                .position(|&v| !(v * v).is_finite())
            {
                return Err(Error::NonFinite {
                    what: "gradient squared",
                    index: r.start + index,
                });
            }
        }
        Ok(())
    }

    fn finish_parallel_adam(
        &mut self,
        cfg: k::AdamCfg,
        opt: &mut Adam,
        meta: &StepMeta,
    ) -> Result<(), Error> {
        let mut p = self.sh.params.write().expect("params write");
        let mut bad_p = false;
        for (t, range) in self.sh.dense_ranges.iter().enumerate() {
            let ac = self.sh.adam_chunks[t].read().expect("chunk read");
            bad_p |= ac.bad_p;
            p.data[range.clone()].copy_from_slice(&ac.p);
        }
        if bad_p {
            finite("weights", &p.data[..self.sh.dense_len])?;
        }
        if self.active.keyed {
            self.copy_table_grads(meta, false)?;
            opt.step_table_ranges(self.sh.lv, &mut p, &self.grad, &self.active.active, cfg)?;
        }
        opt.commit_step();
        Ok(())
    }

    fn step_parallel(
        &mut self,
        c_eff: &Config,
        indices: &[usize],
        uniform_heads: bool,
        inv: f32,
        grad_clip: f32,
        opt: &mut Adam,
    ) -> Result<Loss, Error> {
        let adam_cfg = if grad_clip == 0.0 {
            Some(opt.next_cfg()?)
        } else {
            None
        };
        let do_refresh_q = self.prepare_quant_parallel(c_eff)?;
        {
            let mut task = self.sh.task.write().expect("task write");
            task.kind = TaskKind::BatchGrad;
            task.c = *c_eff;
            task.uniform_heads = uniform_heads;
            task.refresh_quant = do_refresh_q;
            task.adam_cfg = adam_cfg;
            task.indices.clear();
            task.indices.extend_from_slice(indices);
        }
        {
            let mut meta = self.sh.step_meta.lock().expect("meta lock");
            meta.loss = Loss::default();
            meta.err = None;
            let StepMeta {
                grad_tables,
                grad_touched,
                ..
            } = &mut *meta;
            for r in grad_touched.drain(..) {
                grad_tables.data[r].fill(0.0);
            }
        }
        self.sh.next_task.store(0, Ordering::Relaxed);
        self.sh.step_abort.store(false, Ordering::Relaxed);
        self.sh.start_bar.wait();
        execute_task(0, self.sh);

        let meta = self.sh.step_meta.lock().expect("meta lock");
        if let Some(e) = meta.err {
            return Err(e);
        }
        let mut loss = meta.loss;
        if uniform_heads {
            loss.value *= inv;
            loss.policy *= inv;
        }
        finite("loss", &[loss.value, loss.policy])?;
        if self.sh.step_abort.load(Ordering::Acquire) || adam_cfg.is_none() {
            self.check_fallback_meta(&meta)?;
            drop(meta);
            if grad_clip > 0.0 {
                optim::clip_grad(&mut self.grad, grad_clip)?;
            }
            let mut p = self.sh.params.write().expect("params write");
            self.apply_optim(&mut p, opt)?;
            return Ok(loss);
        }
        let cfg = adam_cfg.expect("adam_cfg checked above");
        self.finish_parallel_adam(cfg, opt, &meta)?;
        Ok(loss)
    }

    pub(crate) fn eval_losses(&mut self, c: &Config, idx: &[usize]) -> Result<Eval, Error> {
        if c.quant {
            let p = self.sh.params.read().expect("params read");
            let mut q = self.sh.quant.write().expect("quant write");
            refresh_quant(self.sh.lv, &mut q, &p, false, self.active.table_rows())?;
        }
        if self.sh.threads <= 1 {
            let p = self.sh.params.read().expect("params read");
            let q = self.sh.quant.read().expect("quant read");
            let (_, work) = self.serial_slots.as_mut().expect("serial slots");
            let q_ref = if c.quant { q.as_ref() } else { None };
            return eval_serial(self.sh.lv, c, &p, q_ref, self.sh.d, idx, work);
        }
        {
            let mut task = self.sh.task.write().expect("task write");
            task.kind = TaskKind::EvalHeld;
            task.c = *c;
            task.indices.clear();
            task.indices.extend_from_slice(idx);
        }
        self.sh.next_task.store(0, Ordering::Relaxed);
        self.sh.start_bar.wait();
        execute_task(0, self.sh);
        let mut total = EvalAcc::default();
        for s in 0..SHARDS {
            total.merge((*self.sh.eval_accs[s].lock().expect("eval lock"))?);
        }
        Ok(total.finish())
    }

    pub(crate) fn result_loss(&mut self, c: &Config, at: &[usize]) -> Result<f64, Error> {
        let c_val = Config { value: 1.0, ..*c };
        {
            let p = self.sh.params.read().expect("params read");
            let mut q = self.sh.quant.write().expect("quant write");
            refresh_quant(self.sh.lv, &mut q, &p, false, self.active.table_rows())?;
        }
        if self.sh.threads <= 1 {
            let q_guard = self.sh.quant.read().expect("quant read");
            let q = q_guard.as_ref().expect("quant refreshed");
            let (_, work) = self.serial_slots.as_mut().expect("serial slots");
            let (mut sum, mut n) = (0.0, 0);
            for s in 0..SHARDS {
                let r = shard_bounds(at.len(), s);
                if !r.is_empty() {
                    let (x, k_cnt) = check_shard(self.sh.lv, &c_val, q, self.sh.d, &at[r], work)?;
                    sum += x;
                    n += k_cnt;
                }
            }
            return Ok(sum / n.max(1) as f64);
        }
        {
            let mut task = self.sh.task.write().expect("task write");
            task.kind = TaskKind::CheckResult;
            task.c = c_val;
            task.indices.clear();
            task.indices.extend_from_slice(at);
        }
        self.sh.next_task.store(0, Ordering::Relaxed);
        self.sh.start_bar.wait();
        execute_task(0, self.sh);
        let (mut sum, mut n) = (0.0, 0);
        for s in 0..SHARDS {
            let (x, k_cnt) = (*self.sh.check_accs[s].lock().expect("check lock"))?;
            sum += x;
            n += k_cnt;
        }
        Ok(sum / n.max(1) as f64)
    }
}

fn build_adam_chunks(
    p: &Params,
    dense_ranges: &[Range<usize>],
    threads: usize,
) -> Vec<RwLock<AdamChunk>> {
    if threads <= 1 {
        return Vec::new();
    }
    dense_ranges
        .iter()
        .map(|r| {
            RwLock::new(AdamChunk {
                p: p.data[r.clone()].to_vec(),
                g: vec![0.0; r.len()],
                m: vec![0.0; r.len()],
                v: vec![0.0; r.len()],
                bad_g: false,
                bad_sq: false,
                bad_p: false,
            })
        })
        .collect()
}

fn build_shared<'a>(lv: Level, d: &'a Data, threads: usize, p: Params) -> (Shared<'a>, ActiveRows) {
    let (dims, dense_len) = (p.dims, p.dense_len());
    let active = ActiveRows::new(&p);
    let dense_ranges = partition_aligned(dense_len, threads);
    let adam_chunks = build_adam_chunks(&p, &dense_ranges, threads);
    let shard_bufs = if threads <= 1 {
        Vec::new()
    } else {
        (0..SHARDS)
            .map(|_| RwLock::new(ShardSlot::new(dims)))
            .collect()
    };
    let works = if threads <= 1 {
        Vec::new()
    } else {
        (0..threads).map(|_| RwLock::new(Work::default())).collect()
    };
    let table_dims = if threads > 1 && dims.keyed() {
        dims
    } else {
        Dims {
            cards: 0,
            opts: 0,
            ..dims
        }
    };
    let shared = Shared {
        lv,
        d,
        threads,
        dense_len,
        dense_ranges,
        task: RwLock::new(Task {
            kind: TaskKind::Shutdown,
            c: Config::default(),
            uniform_heads: true,
            refresh_quant: false,
            adam_cfg: None,
            indices: Vec::new(),
        }),
        params: RwLock::new(p),
        quant: RwLock::new(None),
        q_slots: (0..6).map(|_| RwLock::new(QLayerSlot::default())).collect(),
        next_q: AtomicUsize::new(0),
        shard_bufs,
        next_task: AtomicUsize::new(0),
        step_abort: AtomicBool::new(false),
        works,
        adam_chunks,
        step_meta: Mutex::new(StepMeta {
            loss: Loss::default(),
            err: None,
            grad_tables: Params::zeros_of(table_dims),
            grad_touched: Vec::new(),
        }),
        eval_accs: (0..SHARDS)
            .map(|_| Mutex::new(Ok(EvalAcc::default())))
            .collect(),
        check_accs: (0..SHARDS).map(|_| Mutex::new(Ok((0.0, 0)))).collect(),
        start_bar: SyncBarrier::new(threads),
        mid_bar: SyncBarrier::new(threads),
        done_bar: SyncBarrier::new(threads),
    };
    (shared, active)
}

/// Runs `f` with a persistent scoped worker pool owning `p`, returning `p`
/// alongside `f`'s result.
pub(crate) fn with_pool<R>(
    lv: Level,
    d: &Data,
    threads: usize,
    p: Params,
    f: impl FnOnce(&mut FitPool<'_>) -> Result<R, Error>,
) -> Result<(Params, R), Error> {
    let threads = threads.clamp(1, SHARDS);
    let dims = p.dims;
    let (shared, active) = build_shared(lv, d, threads, p);
    let res = if threads <= 1 {
        let mut pool = FitPool {
            sh: &shared,
            grad: Params::zeros_of(dims),
            grad_touched: Vec::new(),
            active,
            serial_slots: Some((
                (0..4).map(|_| ShardSlot::new(dims)).collect(),
                Work::default(),
            )),
        };
        f(&mut pool)
    } else {
        std::thread::scope(|sc| {
            for tid in 1..threads {
                let sh = &shared;
                sc.spawn(move || worker_loop(tid, sh));
            }
            let mut pool = FitPool {
                sh: &shared,
                grad: Params::zeros_of(dims),
                grad_touched: Vec::new(),
                active,
                serial_slots: None,
            };
            let res = f(&mut pool);
            shared.task.write().expect("task write").kind = TaskKind::Shutdown;
            shared.start_bar.wait();
            res
        })
    }?;
    let p_out = shared.params.into_inner().expect("params unwrap");
    Ok((p_out, res))
}
