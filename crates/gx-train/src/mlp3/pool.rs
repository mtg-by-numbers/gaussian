//! Persistent scoped worker pool for `mlp/3` training: eliminates per-batch
//! `std::thread::scope` spawns, reduces dense gradients in L1D-hot strips with
//! thread-count-invariant blocked L2 norm clipping, and runs L2-hot dense
//! `adam_step` inside a persistent [`SyncBarrier`].

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock, RwLockReadGuard};

use gx_simd::Level;
use gx_simd::f32::{self as k, AdamCfg, adam_step};

use crate::attn::data::AttnData;
use crate::batch::SHARDS;
use crate::batch::barrier::{ActiveRows, SyncBarrier, shard_bounds};
use crate::fit::{Policy, shuffle};
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::fit::{
    Mlp3Epoch, Mlp3Settings, StepCtx, Worker, evaluate_parallel_with, oos_score, run_shard,
};
use crate::mlp3::fwd::Mlp3Loss;
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;
use crate::mlp3::step::{
    Mlp3Touched, ShardSlot, add_touched, check_ranges_finite, finish_touched, norm_sq_slice,
    partition_blocks, reduce_dense_chunk, refresh_quant_slot,
};
use crate::{Error, finite};

struct AdamChunk {
    p: Vec<f32>,
    g: Vec<f32>,
    m: Vec<f32>,
    v: Vec<f32>,
    zero_mask: Vec<usize>,
    block_sq: Vec<f64>,
}

#[derive(Default)]
struct Task {
    shutdown: bool,
    c: Mlp3TrainCfg,
    epoch: u32,
    uniform: bool,
    grad_clip: f32,
    adam_cfg: Option<AdamCfg>,
    indices: Vec<usize>,
}

struct StepMeta {
    loss: Mlp3Loss,
    err: Option<Error>,
    grad_tables: Mlp3Params,
    grad_touched: Vec<Range<usize>>,
}

struct Shared<'a> {
    lv: Level,
    seed: u64,
    d: &'a AttnData,
    dense_ranges: Vec<Range<usize>>,
    task: RwLock<Task>,
    params: RwLock<Mlp3Params>,
    quant: RwLock<Option<Mlp3Quant>>,
    shards: Vec<RwLock<ShardSlot>>,
    next_task: AtomicUsize,
    step_abort: AtomicBool,
    clip_bits: AtomicU32,
    workers: Vec<RwLock<Worker>>,
    chunks: Vec<RwLock<AdamChunk>>,
    meta: Mutex<StepMeta>,
    start_bar: SyncBarrier,
    mid_bar: SyncBarrier,
    done_bar: SyncBarrier,
}

fn build_chunks(
    p0: &Mlp3Params,
    no_facts: bool,
    ranges: &[Range<usize>],
) -> Vec<RwLock<AdamChunk>> {
    let mut probe = Mlp3Params {
        layout: p0.layout,
        data: vec![1.0; p0.layout.total_len],
    };
    probe.zero_rows2_untrained(no_facts);
    ranges
        .iter()
        .map(|r| {
            let zero_mask = probe.data[r.clone()]
                .iter()
                .enumerate()
                .filter_map(|(o, &v)| (v == 0.0).then_some(o))
                .collect();
            let len = r.len();
            RwLock::new(AdamChunk {
                p: p0.data[r.clone()].to_vec(),
                g: vec![0.0; len],
                m: vec![0.0; len],
                v: vec![0.0; len],
                zero_mask,
                block_sq: Vec::new(),
            })
        })
        .collect()
}

fn exec_shards(tid: usize, sh: &Shared<'_>, c: Mlp3TrainCfg, epoch: u32, indices: &[usize]) {
    let p = sh.params.read().expect("p");
    let qg = sh.quant.read().expect("q");
    let q = c.quant.then(|| qg.as_ref()).flatten();
    let ctx = StepCtx {
        lv: sh.lv,
        c,
        p: &p,
        q,
        d: sh.d,
        seed: sh.seed,
        epoch,
    };
    let mut wk = sh.workers[tid].write().expect("wk");
    while let s @ 0..SHARDS = sh.next_task.fetch_add(1, Ordering::Relaxed) {
        let mut slot = sh.shards[s].write().expect("shard");
        (slot.err, slot.loss) = (None, Mlp3Loss::default());
        let sl = &indices[shard_bounds(indices.len(), s)];
        if !sl.is_empty() {
            let ShardSlot { g, touched, .. } = &mut *slot;
            match run_shard(ctx, sl, g, touched, &mut wk) {
                Ok(l) => slot.loss = l,
                Err(e) => slot.err = Some(e),
            }
        }
    }
}

fn reduce_meta_tables(
    sh: &Shared<'_>,
    (n, uniform, inv): (usize, bool, f32),
    first_err: Option<Error>,
    guards: &[RwLockReadGuard<'_, ShardSlot>],
    active: &mut ActiveRows,
) {
    let meta = &mut *sh.meta.lock().expect("meta");
    meta.err = first_err;
    if meta.err.is_some() {
        return;
    }
    for (s, slot) in guards.iter().enumerate() {
        if shard_bounds(n, s).is_empty() {
            continue;
        }
        meta.loss.add_assign(slot.loss);
        if active.keyed {
            let dst = (&mut meta.grad_tables, &mut meta.grad_touched, &mut *active);
            let _ = add_touched(sh.lv, &slot.g, &slot.touched.0, dst);
        }
    }
    let dst = (&mut meta.grad_tables, &mut meta.grad_touched, &*active);
    finish_touched(sh.lv, (uniform, inv), dst);
    if check_ranges_finite("gradient", &meta.grad_tables.data, &meta.grad_touched).is_err() {
        sh.step_abort.store(true, Ordering::Release);
    }
}

fn compute_clip_scale(sh: &Shared<'_>, grad_clip: f32) {
    let mut sq: f64 = sh
        .chunks
        .iter()
        .map(|c| c.read().expect("ch").block_sq.iter().sum::<f64>())
        .sum();
    let meta = &mut *sh.meta.lock().expect("meta");
    let gt = &mut meta.grad_tables.data;
    sq += meta
        .grad_touched
        .iter()
        .map(|r| norm_sq_slice(&gt[r.clone()]))
        .sum::<f64>();
    let norm = sq.sqrt();
    let bits = if norm > f64::from(grad_clip) {
        let cs = (f64::from(grad_clip) / norm) as f32;
        meta.grad_touched
            .iter()
            .for_each(|r| k::scale(sh.lv, cs, &mut gt[r.clone()]));
        cs.to_bits()
    } else {
        0
    };
    sh.clip_bits.store(bits, Ordering::Relaxed);
}

fn apply_adam_chunk(tid: usize, sh: &Shared<'_>, adam_cfg: AdamCfg) {
    let cs_bits = sh.clip_bits.load(Ordering::Relaxed);
    let ac = &mut *sh.chunks[tid].write().expect("ch");
    if cs_bits != 0 {
        k::scale(sh.lv, f32::from_bits(cs_bits), &mut ac.g);
    }
    let _ = adam_step(sh.lv, &mut ac.p, &ac.g, &mut ac.m, &mut ac.v, adam_cfg);
    if ac.p.iter().any(|x| !x.is_finite()) {
        sh.step_abort.store(true, Ordering::Release);
    }
    ac.zero_mask.iter().for_each(|&i| ac.p[i] = 0.0);
}

fn exec_batch_grad(tid: usize, sh: &Shared<'_>, active: Option<&mut ActiveRows>) {
    let (uniform, grad_clip, adam_cfg, n) = {
        let t = sh.task.read().expect("task");
        exec_shards(tid, sh, t.c, t.epoch, &t.indices);
        (
            t.uniform,
            t.grad_clip,
            t.adam_cfg.expect("adam"),
            t.indices.len(),
        )
    };
    sh.mid_bar.wait();

    let guards: Vec<_> = sh.shards.iter().map(|s| s.read().expect("shard")).collect();
    let (first_err, inv) = (guards.iter().find_map(|g| g.err), 1.0 / n as f32);
    if first_err.is_some() {
        sh.step_abort.store(true, Ordering::Release);
    } else {
        let ac = &mut *sh.chunks[tid].write().expect("ch");
        let spec = (n, sh.dense_ranges[tid].start, uniform, inv, grad_clip > 0.0);
        if reduce_dense_chunk(sh.lv, spec, &guards, &mut ac.g, &mut ac.block_sq) {
            sh.step_abort.store(true, Ordering::Release);
        }
    }
    if tid == 0 {
        reduce_meta_tables(
            sh,
            (n, uniform, inv),
            first_err,
            &guards,
            active.expect("active"),
        );
    }
    drop(guards);
    sh.done_bar.wait();
    if sh.step_abort.load(Ordering::Acquire) {
        return;
    }
    if grad_clip > 0.0 {
        if tid == 0 {
            compute_clip_scale(sh, grad_clip);
        }
        sh.mid_bar.wait();
    } else if tid == 0 {
        sh.clip_bits.store(0, Ordering::Relaxed);
    }
    apply_adam_chunk(tid, sh, adam_cfg);
    sh.done_bar.wait();
}

fn worker_loop(tid: usize, sh: &Shared<'_>) {
    loop {
        sh.start_bar.wait();
        if sh.task.read().expect("task").shutdown {
            break;
        }
        exec_batch_grad(tid, sh, None);
    }
}

struct PoolDriver<'a> {
    sh: &'a Shared<'a>,
    active: ActiveRows,
    m_tbl: Vec<f32>,
    v_tbl: Vec<f32>,
    pow1: f32,
    pow2: f32,
}

impl<'a> PoolDriver<'a> {
    fn dense_len(&self) -> usize {
        self.sh.dense_ranges.last().map_or(0, |r| r.end)
    }

    fn diagnose_abort(&self) -> Error {
        let meta = self.sh.meta.lock().expect("meta");
        if let Some(e) = meta.err {
            return e;
        }
        let mut buf = vec![0.0f32; self.dense_len()];
        for (t, r) in self.sh.dense_ranges.iter().enumerate() {
            buf[r.clone()].copy_from_slice(&self.sh.chunks[t].read().expect("ch").g);
        }
        if let Err(e) = finite("gradient", &buf) {
            return e;
        }
        if let Err(e) = check_ranges_finite("gradient", &meta.grad_tables.data, &meta.grad_touched)
        {
            return e;
        }
        for (t, r) in self.sh.dense_ranges.iter().enumerate() {
            buf[r.clone()].copy_from_slice(&self.sh.chunks[t].read().expect("ch").p);
        }
        finite("weights", &buf)
            .err()
            .unwrap_or(Error::Input("mlp/3 parallel step aborted"))
    }

    fn finish_params(&mut self, adam_cfg: AdamCfg) -> Result<Mlp3Loss, Error> {
        let mut p = self.sh.params.write().expect("p");
        for (t, r) in self.sh.dense_ranges.iter().enumerate() {
            p.data[r.clone()].copy_from_slice(&self.sh.chunks[t].read().expect("ch").p);
        }
        let meta = self.sh.meta.lock().expect("meta");
        if self.active.keyed {
            let d_off = self.dense_len();
            for r in &self.active.active {
                let tr = r.start - d_off..r.end - d_off;
                let (m, v) = (&mut self.m_tbl[tr.clone()], &mut self.v_tbl[tr]);
                let (pd, gd) = (&mut p.data[r.clone()], &meta.grad_tables.data[r.clone()]);
                adam_step(self.sh.lv, pd, gd, m, v, adam_cfg)?;
            }
            check_ranges_finite("weights", &p.data, &self.active.active)?;
        }
        Ok(meta.loss)
    }

    fn step_batch(
        &mut self,
        mut c: Mlp3TrainCfg,
        epoch: u32,
        batch: &[usize],
        (lr, grad_clip, wd): (f32, f32, f32),
    ) -> Result<(Mlp3Loss, usize, usize), Error> {
        let n = batch.len();
        if n == 0 {
            return Err(Error::Input("an empty batch"));
        }
        let (mut n_val, mut n_pol) = (0usize, 0usize);
        for &i in batch {
            n_val += usize::from(self.sh.d.targets[i].value_len > 0);
            n_pol += usize::from(self.sh.d.targets[i].policy_len > 0);
        }
        let uniform = n_val == n && n_pol == n;
        if !uniform {
            let div = |w: f32, cnt: usize| if cnt > 0 { w / cnt as f32 } else { 0.0 };
            (c.val_w, c.pol_w) = (div(c.val_w, n_val), div(c.pol_w, n_pol));
        }
        (self.pow1, self.pow2) = (self.pow1 * 0.9, self.pow2 * 0.999);
        let adam_cfg = AdamCfg {
            lr,
            b1: 0.9,
            b2: 0.999,
            c1: 1.0 - self.pow1,
            c2: 1.0 - self.pow2,
            eps: 1e-8,
            wd,
        };
        if c.quant {
            let p = self.sh.params.read().expect("p");
            let mut qg = self.sh.quant.write().expect("q");
            refresh_quant_slot(self.sh.lv, &mut qg, &p, &self.active)?;
        }
        {
            let mut task = self.sh.task.write().expect("task");
            (task.shutdown, task.c, task.epoch, task.uniform) = (false, c, epoch, uniform);
            (task.grad_clip, task.adam_cfg) = (grad_clip, Some(adam_cfg));
            task.indices.clear();
            task.indices.extend_from_slice(batch);
        }
        {
            let meta = &mut *self.sh.meta.lock().expect("meta");
            (meta.loss, meta.err) = (Mlp3Loss::default(), None);
            let gt = &mut meta.grad_tables.data;
            meta.grad_touched.drain(..).for_each(|r| gt[r].fill(0.0));
        }
        self.sh.clip_bits.store(0, Ordering::Relaxed);
        self.sh.next_task.store(0, Ordering::Relaxed);
        self.sh.step_abort.store(false, Ordering::Relaxed);
        self.sh.start_bar.wait();
        exec_batch_grad(0, self.sh, Some(&mut self.active));
        if self.sh.step_abort.load(Ordering::Acquire) {
            return Err(self.diagnose_abort());
        }
        Ok((self.finish_params(adam_cfg)?, n_val, n_pol))
    }

    fn shutdown(&self) {
        self.sh.task.write().expect("task").shutdown = true;
        self.sh.start_bar.wait();
    }
}

fn build_shared<'a>(
    lv: Level,
    s: &Mlp3Settings,
    d: &'a AttnData,
    p0: Mlp3Params,
    th: usize,
) -> Result<(Shared<'a>, ActiveRows), Error> {
    let l = p0.layout;
    let dense_ranges = partition_blocks(l.dense_len, th);
    let chunks = build_chunks(&p0, s.cfg.without_facts, &dense_ranges);
    let shards = (0..SHARDS)
        .map(|_| {
            Ok(RwLock::new(ShardSlot {
                g: Mlp3Params::zeros_with_obj_dim(l.cfg, l.obj_dim())?,
                touched: Mlp3Touched::default(),
                loss: Mlp3Loss::default(),
                err: None,
            }))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let offs = [l.card_table.off, l.opt_table.off];
    let dims = [
        (l.cfg.cards as usize, l.cfg.d_obj),
        (l.cfg.opts as usize, l.cfg.d_opt),
    ];
    let active = ActiveRows::from_parts(l.dense_len, offs, dims, &p0.data);
    let meta = StepMeta {
        loss: Mlp3Loss::default(),
        err: None,
        grad_tables: Mlp3Params::zeros_with_obj_dim(l.cfg, l.obj_dim())?,
        grad_touched: Vec::new(),
    };
    let sh = Shared {
        lv,
        seed: s.seed,
        d,
        dense_ranges,
        task: RwLock::new(Task::default()),
        params: RwLock::new(p0),
        quant: RwLock::new(None),
        shards,
        next_task: AtomicUsize::new(0),
        step_abort: AtomicBool::new(false),
        clip_bits: AtomicU32::new(0),
        workers: (0..th).map(|_| RwLock::new(Worker::default())).collect(),
        chunks,
        meta: Mutex::new(meta),
        start_bar: SyncBarrier::new(th),
        mid_bar: SyncBarrier::new(th),
        done_bar: SyncBarrier::new(th),
    };
    Ok((sh, active))
}

fn run_epochs(
    lv: Level,
    s: &Mlp3Settings,
    d: &AttnData,
    th: usize,
    driver: &mut PoolDriver<'_>,
    mut on_epoch: impl FnMut(&Mlp3Epoch),
) -> Result<Mlp3Params, Error> {
    let mut order = d.train.clone();
    let track_best = s.best_epoch && !d.held.is_empty();
    let pol_active = s.policy != Policy::None && s.cfg.pol_w > 0.0;
    let (mut best_score, mut best_params) = (f64::INFINITY, None);
    for epoch in 0..s.epochs {
        shuffle(&mut order, s.seed, epoch);
        let quant = epoch >= s.float_epochs;
        let lr = s.lr_decay.lr(s.lr, epoch, s.epochs);
        let cfg = Mlp3TrainCfg { quant, ..s.cfg };
        let (mut tv, mut tp, mut nv, mut np) = (0.0f64, 0.0f64, 0usize, 0usize);
        for chunk in order.chunks(s.batch) {
            let (bl, bv, bp) =
                driver.step_batch(cfg, epoch, chunk, (lr, s.grad_clip, s.weight_decay))?;
            (tv, tp) = (tv + f64::from(bl.value), tp + f64::from(bl.policy));
            (nv, np) = (nv + bv, np + bp);
        }
        let eval = {
            let p = driver.sh.params.read().expect("p");
            let mut qg = driver.sh.quant.write().expect("q");
            if quant {
                refresh_quant_slot(lv, &mut qg, &p, &driver.active)?;
            }
            let q_ev = quant.then(|| qg.as_ref()).flatten();
            evaluate_parallel_with(lv, (&p, q_ev), (d, &d.held), s.cfg.without_facts, th)?
        };
        let score = if track_best {
            oos_score(&eval, pol_active)
        } else {
            f64::INFINITY
        };
        let best = score < best_score;
        if best {
            (best_score, best_params) = (score, Some(driver.sh.params.read().expect("p").clone()));
        }
        let (train_val, train_pol) = (tv / nv.max(1) as f64, tp / np.max(1) as f64);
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
    Ok(best_params.unwrap_or_else(|| driver.sh.params.read().expect("p").clone()))
}

/// Runs multi-threaded `mlp/3` training inside a single persistent worker pool
/// (zero per-batch OS thread spawns, parallel L1D-strip reduce, L2-hot Adam).
pub(crate) fn fit_with_pool(
    lv: Level,
    s: &Mlp3Settings,
    d: &AttnData,
    p0: Mlp3Params,
    th: usize,
    on_epoch: impl FnMut(&Mlp3Epoch),
) -> Result<Mlp3Params, Error> {
    let tbl_len = p0.layout.total_len - p0.layout.dense_len;
    let (sh, active) = build_shared(lv, s, d, p0, th)?;
    let mut driver = PoolDriver {
        sh: &sh,
        active,
        m_tbl: vec![0.0; tbl_len],
        v_tbl: vec![0.0; tbl_len],
        pow1: 1.0,
        pow2: 1.0,
    };
    std::thread::scope(|scope| {
        for tid in 1..th {
            let sh_ref = &sh;
            scope.spawn(move || worker_loop(tid, sh_ref));
        }
        let out = run_epochs(lv, s, d, th, &mut driver, on_epoch);
        driver.shutdown();
        out
    })
}
