//! Worker execution loop for the persistent fit pool: tapered super-batched
//! shard execution (12 groups of 4 shards + 16 single tail shards = 64 shards
//! in one low-barrier wave), parallel group-of-8 `sum_slices` reduction with
//! fused scaling/finiteness, and parallel L2-hot `Adam::step`.

use super::SHARDS;
use super::barrier::{EvalAcc, SyncBarrier, check_shard, eval_shard, shard_bounds};
use crate::Error;
use crate::batch::Sample;
use crate::cards::Touched;
use crate::fit::Data;
use crate::net::{self, Config, Loss, ShardOut, Work};
use crate::param::{Layer, Params};
use crate::quant::{QLayer, Quant};
use gx_infer::mlp::Dims;
use gx_simd::Level;
use gx_simd::f32 as k;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock, RwLockReadGuard};

/// L1D-resident strip size (4 KiB) for parallel shard-order gradient reduction.
const REDUCE_STRIP: usize = 1024;
/// Number of 4-shard super-batches before tapering to 1-shard tail tasks
/// (`12 * 4 + 16 * 1 = 64` shards, amortising weight L2 loads 4x for 75% of
/// the batch while keeping tail imbalance <= 1/64 across 4, 6, 8, and 12 threads).
const SUPER_GROUPS: usize = 12;
/// Shards stacked per super-batch group.
pub const SUPER_SIZE: usize = 4;
/// Total dynamic work-stealing tasks per training step (`12 + 16 = 28`).
pub const TOTAL_TASKS: usize = SUPER_GROUPS + (SHARDS - SUPER_GROUPS * SUPER_SIZE);

/// Layer order for parallel `Quant` refresh: largest dense layers first so
/// `Option` (59k), `Seat` (53k), `Trunk` (33k), and `Obj+Val+Pol` (3.3k) run
/// concurrently across worker threads.
const Q_ORDER: [usize; 6] = [4, 1, 2, 0, 3, 5];

/// Dense layers indexed `0..6`.
const LAYER_ORDER: [Layer; 6] = [
    Layer::Obj,
    Layer::Seat,
    Layer::Trunk,
    Layer::Value,
    Layer::Option,
    Layer::Policy,
];

/// Maps dynamic task id `0..TOTAL_TASKS` to its contiguous shard range `s0..s1`.
#[inline]
pub fn task_shards(task_id: usize) -> Range<usize> {
    if task_id < SUPER_GROUPS {
        let s0 = task_id * SUPER_SIZE;
        s0..s0 + SUPER_SIZE
    } else {
        let s = SUPER_GROUPS * SUPER_SIZE + (task_id - SUPER_GROUPS);
        s..s + 1
    }
}

/// One shard's gradient, touched card-table ranges, loss, and error slot.
pub struct ShardSlot {
    /// Shard gradient buffer.
    pub g: Params,
    /// Card-table ranges touched by this shard.
    pub touched: Touched,
    /// Summed losses across this shard's samples.
    pub loss: Loss,
    /// First error observed in this shard, if any.
    pub err: Option<Error>,
}

impl ShardSlot {
    /// Allocates a zeroed shard slot for net widths `dims`.
    pub fn new(dims: Dims) -> ShardSlot {
        ShardSlot {
            g: Params::zeros_of(dims),
            touched: Touched::default(),
            loss: Loss::default(),
            err: None,
        }
    }
}

/// Per-worker L2-hot dense parameter, gradient, and Adam moment slice.
#[derive(Default)]
pub struct AdamChunk {
    /// Parameter slice.
    pub p: Vec<f32>,
    /// Reduced gradient slice.
    pub g: Vec<f32>,
    /// Adam first-moment slice.
    pub m: Vec<f32>,
    /// Adam second-moment slice.
    pub v: Vec<f32>,
    /// True if any reduced gradient element was non-finite.
    pub bad_g: bool,
    /// True if any squared gradient element overflowed.
    pub bad_sq: bool,
    /// True if any updated weight element was non-finite.
    pub bad_p: bool,
}

/// What the persistent workers execute on the next wakeup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    /// Tapered super-batched gradient, reduction, and optional Adam update.
    BatchGrad,
    /// Parallel held-out loss/top-1/saturation evaluation.
    EvalHeld,
    /// Parallel `--checks` integer value loss evaluation.
    CheckResult,
    /// Terminate worker threads cleanly.
    Shutdown,
}

/// Per-layer reusable buffers for parallel `Quant` refresh.
#[derive(Default)]
pub struct QLayerSlot {
    /// Quantised layer moved out for in-place parallel refresh.
    pub ql: Option<QLayer>,
    /// Dequantised weight scratch for this layer.
    pub dw: Vec<f32>,
    /// Dequantised bias scratch for this layer.
    pub db: Vec<f32>,
    /// Error during refresh, if any.
    pub err: Option<Error>,
}

/// Shared per-step parameters read by all workers (written by main before `start_bar`).
pub struct Task {
    /// Active task kind.
    pub kind: TaskKind,
    /// Effective net config (with head-averaged weights for non-uniform batches).
    pub c: Config,
    /// True when every sample carries both value and policy targets.
    pub uniform_heads: bool,
    /// True when workers should run parallel 6-layer `Quant` refresh first.
    pub refresh_quant: bool,
    /// Present when workers should run parallel dense `Adam::step` directly.
    pub adam_cfg: Option<k::AdamCfg>,
    /// Sample indices into `Data` for this step/eval/check.
    pub indices: Vec<usize>,
}

/// Step-accumulated loss, error, and sparse table gradient state (written by `tid = 0`).
pub struct StepMeta {
    /// Summed step losses across all shards.
    pub loss: Loss,
    /// First shard or quant-refresh error, if any.
    pub err: Option<Error>,
    /// Reduced sparse card-table gradient accumulator.
    pub grad_tables: Params,
    /// Sorted, deduplicated touched card-table ranges.
    pub grad_touched: Vec<Range<usize>>,
}

/// Shared state borrowed by all persistent worker threads for the lifetime of one fit.
pub struct Shared<'a> {
    /// SIMD dispatch level.
    pub lv: Level,
    /// Training and held-out dataset.
    pub d: &'a Data,
    /// Worker thread count (including main thread `tid = 0`).
    pub threads: usize,
    /// Number of dense parameters preceding card tables.
    pub dense_len: usize,
    /// Disjoint 16-float-aligned dense ranges, one per worker.
    pub dense_ranges: Vec<Range<usize>>,
    /// Active task description.
    pub task: RwLock<Task>,
    /// Current float weights.
    pub params: RwLock<Params>,
    /// Current quantised shadow weights.
    pub quant: RwLock<Option<Quant>>,
    /// Per-layer slots for parallel `Quant` refresh.
    pub q_slots: Vec<RwLock<QLayerSlot>>,
    /// Work-stealing cursor for parallel `Quant` refresh.
    pub next_q: AtomicUsize,
    /// Per-shard gradient and loss buffers (`SHARDS` entries).
    pub shard_bufs: Vec<RwLock<ShardSlot>>,
    /// Work-stealing cursor for shard tasks / eval / checks.
    pub next_task: AtomicUsize,
    /// Set when any shard fails or a gradient/loss is non-finite.
    pub step_abort: AtomicBool,
    /// Per-worker reusable net scratch buffers.
    pub works: Vec<RwLock<Work>>,
    /// Per-worker L2-hot dense Adam chunks.
    pub adam_chunks: Vec<RwLock<AdamChunk>>,
    /// Step loss, error, and sparse table reduction state.
    pub step_meta: Mutex<StepMeta>,
    /// Per-shard held-out evaluation outputs (`SHARDS` entries).
    pub eval_accs: Vec<Mutex<Result<EvalAcc, Error>>>,
    /// Per-shard `--checks` outputs (`SHARDS` entries).
    pub check_accs: Vec<Mutex<Result<(f64, usize), Error>>>,
    /// Wakeup barrier for starting a task.
    pub start_bar: SyncBarrier,
    /// Mid-step barrier separating phases.
    pub mid_bar: SyncBarrier,
    /// Completion barrier for finishing a task/phase.
    pub done_bar: SyncBarrier,
}

/// Runs a super-batch of `s_range` shards (`1..=4` shards) into `slots[0..len]`.
pub fn run_super_group<'a>(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    (d, indices, s_range): (&'a Data, &[usize], Range<usize>),
    slots: &mut [&mut ShardSlot],
    work: &mut Work,
    samples: &mut Vec<Sample<'a>>,
) {
    let n = indices.len();
    samples.clear();
    let mut bounds = [(0usize, 0usize); SUPER_SIZE];
    let mut any_non_empty = false;
    for (k_i, s) in s_range.enumerate() {
        let slot = &mut slots[k_i];
        slot.err = None;
        slot.loss = Loss::default();
        let ShardSlot { g, touched, .. } = slot;
        touched.clear_tables(g);
        let r = shard_bounds(n, s);
        let start = samples.len();
        if !r.is_empty() {
            any_non_empty = true;
            samples.extend(indices[r].iter().map(|&idx| d.sample(idx)));
            touched.note(pq.0, samples[start..].iter().map(|x| x.input));
        }
        bounds[k_i] = (start, samples.len());
    }
    if !any_non_empty {
        return;
    }
    if slots.len() == 1 {
        let ShardSlot { g, loss, err, .. } = slots[0];
        match net::loss_grad_batch(lv, c, pq, samples, work, g) {
            Ok(l) => *loss = l,
            Err(e) => *err = Some(e),
        }
        return;
    }
    let mut outs: Vec<ShardOut<'_>> = slots
        .iter_mut()
        .enumerate()
        .map(|(k_i, slot)| ShardOut {
            samples_start: bounds[k_i].0,
            samples_end: bounds[k_i].1,
            g: &mut slot.g,
            loss: Loss::default(),
        })
        .collect();
    let res = net::loss_grad_super_batch(lv, c, pq, samples, &mut outs, work);
    let mut losses = [Loss::default(); SUPER_SIZE];
    for (k_i, sh) in outs.iter().enumerate() {
        losses[k_i] = sh.loss;
    }
    drop(outs);
    match res {
        Ok(()) => {
            for (k_i, slot) in slots.iter_mut().enumerate() {
                slot.loss = losses[k_i];
            }
        }
        Err(e) => slots[0].err = Some(e),
    }
}

/// Refreshes the 6 dense layers of `sh.quant` in parallel across workers.
fn refresh_quant_parallel(tid: usize, sh: &Shared<'_>) {
    let p = sh.params.read().expect("params read");
    loop {
        let ord = sh.next_q.fetch_add(1, Ordering::Relaxed);
        if ord >= Q_ORDER.len() {
            break;
        }
        let i = Q_ORDER[ord];
        let mut qs = sh.q_slots[i].write().expect("q_slot write");
        let QLayerSlot { ql, dw, db, err } = &mut *qs;
        if let Some(layer) = ql.as_mut() {
            *err = Quant::refresh_layer_into(sh.lv, &p, i, layer, dw, db).err();
        }
    }
    drop(p);
    sh.mid_bar.wait();
    if tid == 0 {
        let mut q_guard = sh.quant.write().expect("quant write");
        let q = q_guard.as_mut().expect("quant initialised");
        let mut first_q_err = None;
        q.layers.clear();
        for (i, &layer_id) in LAYER_ORDER.iter().enumerate() {
            let mut qs = sh.q_slots[i].write().expect("q_slot write");
            if first_q_err.is_none() {
                first_q_err = qs.err.take();
            }
            if let Some(layer) = qs.ql.take() {
                q.layers.push(layer);
            }
            let (dw, db) = q.deq.layer_mut(layer_id);
            dw.copy_from_slice(&qs.dw);
            db.copy_from_slice(&qs.db);
        }
        if let Some(e) = first_q_err {
            sh.step_meta.lock().expect("meta lock").err = Some(e);
            sh.step_abort.store(true, Ordering::Release);
        }
    }
    sh.done_bar.wait();
}

/// Dynamic work-stealing loop over `TOTAL_TASKS` tapered shard super-groups.
fn exec_shard_tasks(tid: usize, sh: &Shared<'_>, c: &Config, indices: &[usize]) {
    let mut samples = Vec::new();
    let p = sh.params.read().expect("params read");
    let q_guard = sh.quant.read().expect("quant read");
    let pq = (&*p, if c.quant { q_guard.as_ref() } else { None });
    let mut work = sh.works[tid].write().expect("work write");
    loop {
        let t_id = sh.next_task.fetch_add(1, Ordering::Relaxed);
        if t_id >= TOTAL_TASKS {
            break;
        }
        let sr = task_shards(t_id);
        let mut guards: Vec<_> = sh.shard_bufs[sr.clone()]
            .iter()
            .map(|s| s.write().expect("shard write"))
            .collect();
        let mut refs: Vec<&mut ShardSlot> = guards.iter_mut().map(|g| &mut **g).collect();
        run_super_group(
            sh.lv,
            c,
            pq,
            (sh.d, indices, sr),
            &mut refs,
            &mut work,
            &mut samples,
        );
    }
}

/// Reduces `tid`'s dense parameter slice across active shards in exact shard order.
fn reduce_dense_chunk(
    tid: usize,
    sh: &Shared<'_>,
    (n, uniform_heads, inv): (usize, bool, f32),
    guards: &[RwLockReadGuard<'_, ShardSlot>],
) {
    let range = sh.dense_ranges[tid].clone();
    let mut ac = sh.adam_chunks[tid].write().expect("chunk write");
    ac.g.resize(range.len(), 0.0);
    let mut active_slots = [0usize; SHARDS];
    let mut n_active = 0usize;
    for s in 0..SHARDS {
        if !shard_bounds(n, s).is_empty() {
            active_slots[n_active] = s;
            n_active += 1;
        }
    }
    let mut srcs: [&[f32]; SHARDS] = [&[]; SHARDS];
    let (mut bad_g, mut bad_sq, mut off) = (false, false, 0usize);
    while off < ac.g.len() {
        let len = (ac.g.len() - off).min(REDUCE_STRIP);
        let (g_lo, g_hi) = (range.start + off, range.start + off + len);
        for (dst, &s) in srcs[..n_active].iter_mut().zip(&active_slots[..n_active]) {
            *dst = &guards[s].g.data[g_lo..g_hi];
        }
        let _ = k::sum_slices(sh.lv, &mut ac.g[off..off + len], &srcs[..n_active], false);
        if uniform_heads {
            k::scale(sh.lv, inv, &mut ac.g[off..off + len]);
        }
        for &v in &ac.g[off..off + len] {
            bad_g |= !v.is_finite();
            bad_sq |= !(v * v).is_finite();
        }
        off += len;
    }
    ac.bad_g = bad_g;
    ac.bad_sq = bad_sq;
    if bad_g || bad_sq {
        sh.step_abort.store(true, Ordering::Release);
    }
}

/// Reduces step losses and sparse card-table gradients on `tid = 0`.
fn reduce_meta_tables(
    sh: &Shared<'_>,
    (n, uniform_heads, inv): (usize, bool, f32),
    first_err: Option<Error>,
    guards: &[RwLockReadGuard<'_, ShardSlot>],
) {
    let mut meta = sh.step_meta.lock().expect("meta lock");
    meta.err = first_err;
    if meta.err.is_some() {
        return;
    }
    let keyed = meta.grad_tables.dims.keyed();
    for (s, slot) in guards.iter().enumerate() {
        if shard_bounds(n, s).is_empty() {
            continue;
        }
        meta.loss.value += slot.loss.value;
        meta.loss.policy += slot.loss.policy;
        if keyed {
            for r in slot.touched.ranges() {
                let dst = &mut meta.grad_tables.data[r.clone()];
                let _ = k::axpy(sh.lv, 1.0, &slot.g.data[r.clone()], dst);
                meta.grad_touched.push(r.clone());
            }
        }
    }
    let (mut lv_v, mut lv_p) = (meta.loss.value, meta.loss.policy);
    if uniform_heads {
        (lv_v, lv_p) = (lv_v * inv, lv_p * inv);
    }
    if !lv_v.is_finite() || !lv_p.is_finite() {
        sh.step_abort.store(true, Ordering::Release);
    }
    if !keyed {
        return;
    }
    meta.grad_touched.sort_unstable_by_key(|r| r.start);
    meta.grad_touched.dedup();
    let StepMeta {
        grad_tables,
        grad_touched,
        ..
    } = &mut *meta;
    for r in grad_touched.iter() {
        if uniform_heads {
            k::scale(sh.lv, inv, &mut grad_tables.data[r.clone()]);
        }
        if grad_tables.data[r.clone()]
            .iter()
            .any(|&v| !v.is_finite() || !(v * v).is_finite())
        {
            sh.step_abort.store(true, Ordering::Release);
        }
    }
}

fn exec_batch_grad(tid: usize, sh: &Shared<'_>, task: RwLockReadGuard<'_, Task>) {
    let (c, uniform_heads, do_refresh_q, adam_cfg, n) = (
        task.c,
        task.uniform_heads,
        task.refresh_quant,
        task.adam_cfg,
        task.indices.len(),
    );
    if do_refresh_q {
        refresh_quant_parallel(tid, sh);
    }
    if sh.step_abort.load(Ordering::Acquire) {
        drop(task);
        return;
    }
    exec_shard_tasks(tid, sh, &c, &task.indices);
    drop(task);
    sh.mid_bar.wait();

    let guards: Vec<_> = sh
        .shard_bufs
        .iter()
        .map(|s| s.read().expect("shard read"))
        .collect();
    let first_err = guards.iter().find_map(|g| g.err);
    let scale = (n, uniform_heads, 1.0 / n as f32);
    if first_err.is_some() {
        sh.step_abort.store(true, Ordering::Release);
    } else {
        reduce_dense_chunk(tid, sh, scale, &guards);
    }
    if tid == 0 {
        reduce_meta_tables(sh, scale, first_err, &guards);
    }
    drop(guards);
    sh.done_bar.wait();

    if let Some(cfg) = adam_cfg
        && !sh.step_abort.load(Ordering::Acquire)
    {
        let mut ac = sh.adam_chunks[tid].write().expect("chunk write");
        let AdamChunk {
            p, g, m, v, bad_p, ..
        } = &mut *ac;
        let _ = k::adam_step(sh.lv, p, g, m, v, cfg);
        *bad_p = p.iter().any(|x| !x.is_finite());
        drop(ac);
        sh.mid_bar.wait();
    }
}

fn exec_eval_held(tid: usize, sh: &Shared<'_>, task: RwLockReadGuard<'_, Task>) {
    let (c, n) = (task.c, task.indices.len());
    let p = sh.params.read().expect("params read");
    let q_guard = sh.quant.read().expect("quant read");
    let pq = (&*p, if c.quant { q_guard.as_ref() } else { None });
    let mut work = sh.works[tid].write().expect("work write");
    loop {
        let s = sh.next_task.fetch_add(1, Ordering::Relaxed);
        if s >= SHARDS {
            break;
        }
        let r = shard_bounds(n, s);
        let res = if r.is_empty() {
            Ok(EvalAcc::default())
        } else {
            eval_shard(sh.lv, &c, pq, sh.d, &task.indices[r], &mut work)
        };
        *sh.eval_accs[s].lock().expect("eval lock") = res;
    }
    drop(work);
    drop(q_guard);
    drop(p);
    drop(task);
    sh.done_bar.wait();
}

fn exec_check_result(tid: usize, sh: &Shared<'_>, task: RwLockReadGuard<'_, Task>) {
    let (c, n) = (task.c, task.indices.len());
    let q_guard = sh.quant.read().expect("quant read");
    let q = q_guard.as_ref().expect("quant refreshed for check");
    let mut work = sh.works[tid].write().expect("work write");
    loop {
        let s = sh.next_task.fetch_add(1, Ordering::Relaxed);
        if s >= SHARDS {
            break;
        }
        let r = shard_bounds(n, s);
        let res = if r.is_empty() {
            Ok((0.0, 0))
        } else {
            check_shard(sh.lv, &c, q, sh.d, &task.indices[r], &mut work)
        };
        *sh.check_accs[s].lock().expect("check lock") = res;
    }
    drop(work);
    drop(q_guard);
    drop(task);
    sh.done_bar.wait();
}

/// Runs one worker's portion (`tid`) of the active task.
pub fn execute_task(tid: usize, sh: &Shared<'_>) {
    let task = sh.task.read().expect("task read");
    match task.kind {
        TaskKind::BatchGrad => exec_batch_grad(tid, sh, task),
        TaskKind::EvalHeld => exec_eval_held(tid, sh, task),
        TaskKind::CheckResult => exec_check_result(tid, sh, task),
        TaskKind::Shutdown => {}
    }
}

/// Persistent worker thread entry point.
pub fn worker_loop(tid: usize, sh: &Shared<'_>) {
    loop {
        sh.start_bar.wait();
        if sh.task.read().expect("task read").kind == TaskKind::Shutdown {
            break;
        }
        execute_task(tid, sh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::{Corpus, Record};
    use crate::fit::Settings;
    use gx_encode::rows::ROWS_2;
    use gx_infer::kit::fixed;

    #[test]
    fn task_shards_tiles_all_64_shards_with_tapered_schedule() {
        let mut cursor = 0usize;
        for t in 0..TOTAL_TASKS {
            let r = task_shards(t);
            assert_eq!(r.start, cursor);
            let expected_len = if t < SUPER_GROUPS { SUPER_SIZE } else { 1 };
            assert_eq!(r.len(), expected_len);
            cursor = r.end;
        }
        assert_eq!(cursor, SHARDS);
        assert_eq!(TOTAL_TASKS, 28);
    }

    #[test]
    fn run_super_group_matches_per_shard_batched_bits() {
        let records: Vec<Record> = (0..12u8)
            .map(|i| {
                let mut o = fixed(&ROWS_2, i % 3);
                o.n = 4;
                o.options.truncate(ROWS_2.option_cells(4));
                let mut cells = Vec::new();
                for (b, &r) in o.rows.iter().enumerate() {
                    let len = usize::from(r) * ROWS_2.blocks[b].width();
                    cells.extend_from_slice(&o.cells[ROWS_2.offset(b)..][..len]);
                }
                Record {
                    seed: u64::from(i / 4) + 1,
                    rows: o.rows,
                    cells,
                    options: o.options,
                    n: o.n,
                    visits: vec![4, 2, 1, 1],
                    root: vec![400_000, 300_000, 200_000, 100_000],
                    shares: vec![1_000_000, 0, 0, 0],
                    ..Record::empty()
                }
            })
            .collect();
        let corpus = Corpus {
            key: 0,
            cached: false,
            one: 1_000_000,
            seats: 4,
            digests: Vec::new(),
            records,
        };
        let s = Settings {
            holdout: 0.0,
            ..Settings::default()
        };
        let d = Data::new(&corpus, &s).expect("data");
        let indices: Vec<usize> = (0..d.inputs.len()).collect();
        let p = Params::init_of(Dims::V1, 9);
        let q_owned = Quant::new(&p).expect("quant");
        let lv = Level::detect();
        for quant in [false, true] {
            let c = Config {
                quant,
                ..Config::default()
            };
            let pq = (&p, quant.then_some(&q_owned));
            let mut work = Work::default();
            let mut samples = Vec::new();
            // Compare 4-shard super-group (0..4) and 1-shard tail (48..49) against loss_grad_batch.
            for range in [0..4usize, 48..49usize] {
                let mut slots: Vec<ShardSlot> =
                    (0..range.len()).map(|_| ShardSlot::new(Dims::V1)).collect();
                let mut refs: Vec<&mut ShardSlot> = slots.iter_mut().collect();
                run_super_group(
                    lv,
                    &c,
                    pq,
                    (&d, &indices, range.clone()),
                    &mut refs,
                    &mut work,
                    &mut samples,
                );
                for (slot, shard_id) in slots.iter().zip(range) {
                    assert!(slot.err.is_none());
                    let r = shard_bounds(indices.len(), shard_id);
                    let sh_samples: Vec<Sample<'_>> =
                        indices[r].iter().map(|&idx| d.sample(idx)).collect();
                    let mut g_ref = Params::zeros_of(Dims::V1);
                    let l_ref =
                        net::loss_grad_batch(lv, &c, pq, &sh_samples, &mut work, &mut g_ref)
                            .expect("ref");
                    assert_eq!(
                        (slot.loss.value.to_bits(), slot.loss.policy.to_bits()),
                        (l_ref.value.to_bits(), l_ref.policy.to_bits())
                    );
                    assert!(
                        slot.g
                            .data
                            .iter()
                            .zip(&g_ref.data)
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                }
            }
        }
    }
}
