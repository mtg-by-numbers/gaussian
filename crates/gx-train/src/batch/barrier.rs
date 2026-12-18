//! Synchronization barrier, active card-row tracking, and shard evaluation
//! helpers shared by [`super`] and `fit`.

use super::{SHARDS, Sample};
use crate::Error;
use crate::fit::{Data, Eval, Mean, Saturation, active_count, first_max_masked};
use crate::net::{self, Config, Target, Work};
use crate::param::Params;
use crate::quant::Quant;
use gx_simd::Level;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

/// Spin iterations before parking on the condvar (~40-80 us on Zen 5).
const SPIN_ITERS: usize = 16_384;
/// Samples stacked per batched GEMM during held-out evaluation.
const EVAL_CHUNK: usize = 16;

/// Low-latency hybrid spin + condvar reusable barrier (zero syscalls in steady
/// state, deadlock-free via SeqCst Dekker ordering on `epoch` / `parked`).
pub struct SyncBarrier {
    n: usize,
    epoch: AtomicUsize,
    arrived: AtomicUsize,
    parked: AtomicUsize,
    mu: Mutex<()>,
    cv: Condvar,
}

impl SyncBarrier {
    /// Creates a reusable barrier for `n` threads.
    pub fn new(n: usize) -> SyncBarrier {
        SyncBarrier {
            n,
            epoch: AtomicUsize::new(0),
            arrived: AtomicUsize::new(0),
            parked: AtomicUsize::new(0),
            mu: Mutex::new(()),
            cv: Condvar::new(),
        }
    }

    /// Blocks until all `n` participating threads reach this barrier.
    pub fn wait(&self) {
        let my_ep = self.epoch.load(Ordering::Acquire);
        if self.arrived.fetch_add(1, Ordering::AcqRel) + 1 == self.n {
            self.arrived.store(0, Ordering::Relaxed);
            self.epoch.store(my_ep.wrapping_add(1), Ordering::SeqCst);
            if self.parked.load(Ordering::SeqCst) > 0 {
                let _g = self.mu.lock().expect("barrier lock");
                self.cv.notify_all();
            }
            return;
        }
        for _ in 0..SPIN_ITERS {
            if self.epoch.load(Ordering::Acquire) != my_ep {
                return;
            }
            core::hint::spin_loop();
        }
        let mut g = self.mu.lock().expect("barrier lock");
        self.parked.fetch_add(1, Ordering::SeqCst);
        while self.epoch.load(Ordering::SeqCst) == my_ep {
            g = self.cv.wait(g).expect("barrier wait");
        }
        self.parked.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Per-shard held-out evaluation accumulator.
#[derive(Clone, Copy, Debug, Default)]
pub struct EvalAcc {
    /// Summed value losses.
    pub val: f64,
    /// Summed policy losses.
    pub pol: f64,
    /// Samples with a value target.
    pub n_val: usize,
    /// Samples with a policy target.
    pub n_pol: usize,
    /// Top-1 policy accuracy `(correct, eligible)`.
    pub top1: (u32, u32),
    /// Clamped-layer saturation counts.
    pub sat: [Saturation; 4],
}

impl EvalAcc {
    /// Merges a shard's partial evaluation counts into `self`.
    pub fn merge(&mut self, part: EvalAcc) {
        self.val += part.val;
        self.pol += part.pol;
        self.n_val += part.n_val;
        self.n_pol += part.n_pol;
        self.top1.0 += part.top1.0;
        self.top1.1 += part.top1.1;
        for (dst, src) in self.sat.iter_mut().zip(part.sat) {
            dst.merge(src);
        }
    }

    /// Converts accumulated sums into mean held-out [`Eval`] statistics.
    pub fn finish(self) -> Eval {
        Eval {
            loss: Mean {
                value: self.val / self.n_val.max(1) as f64,
                policy: self.pol / self.n_pol.max(1) as f64,
            },
            top1: self.top1,
            sat: self.sat,
        }
    }
}

/// Partitions `0..len` into `threads` disjoint 16-float-aligned ranges.
pub fn partition_aligned(len: usize, threads: usize) -> Vec<Range<usize>> {
    let mut out = Vec::with_capacity(threads);
    let blocks = len.div_ceil(16);
    for t in 0..threads {
        let lo = (t * blocks / threads * 16).min(len);
        let hi = ((t + 1) * blocks / threads * 16).min(len);
        out.push(lo..hi);
    }
    out
}

/// Sample range for shard `s` of `SHARDS` over `n` items.
#[inline]
pub fn shard_bounds(n: usize, s: usize) -> Range<usize> {
    s * n / SHARDS..(s + 1) * n / SHARDS
}

/// Evaluates one shard of held-out indices using batched forward passes.
pub fn eval_shard(
    lv: Level,
    c: &Config,
    pq: (&Params, Option<&Quant>),
    d: &Data,
    idx: &[usize],
    w: &mut Work,
) -> Result<EvalAcc, Error> {
    let mut acc = EvalAcc::default();
    let mut buf: Vec<Sample<'_>> = Vec::with_capacity(EVAL_CHUNK);
    for chunk in idx.chunks(EVAL_CHUNK) {
        buf.clear();
        buf.extend(chunk.iter().map(|&i| d.sample(i)));
        net::forward_batch_eval(lv, c, pq, &buf, w, |j, l, pol_logits| {
            let s = &buf[j];
            if !s.target.value.is_empty() {
                acc.val += f64::from(l.value);
                acc.n_val += 1;
            }
            if !s.target.policy.is_empty() {
                acc.pol += f64::from(l.policy);
                acc.n_pol += 1;
                if active_count(s.target.policy_mask, s.input.opts) >= 2 {
                    acc.top1.1 += 1;
                    acc.top1.0 += u32::from(
                        first_max_masked(pol_logits, s.target.policy_mask)
                            == first_max_masked(s.target.policy, s.target.policy_mask),
                    );
                }
            }
        })?;
        for (st, act) in acc.sat.iter_mut().zip(w.clamped()) {
            st.observe(act);
        }
    }
    Ok(acc)
}

/// Runs a `--checks` shard (`value_loss_quant` against `d.results`).
pub fn check_shard(
    lv: Level,
    c: &Config,
    q: &Quant,
    d: &Data,
    at: &[usize],
    w: &mut Work,
) -> Result<(f64, usize), Error> {
    let (mut sum, mut n) = (0.0, 0);
    for &k_idx in at {
        let t = Target {
            value: &d.results[k_idx],
            ..Target::default()
        };
        if !t.value.is_empty() {
            let x = &d.inputs[d.held[k_idx]];
            sum += f64::from(net::value_loss_quant(lv, c, q, x, &t, w)?);
            n += 1;
        }
    }
    Ok((sum, n))
}

/// Evaluates `idx` serially using the exact same `SHARDS` shard order as the
/// parallel pool (`eval_losses` at `threads = 1`).
pub fn eval_serial(
    lv: Level,
    c: &Config,
    p: &Params,
    q: Option<&Quant>,
    d: &Data,
    idx: &[usize],
    w: &mut Work,
) -> Result<Eval, Error> {
    let mut total = EvalAcc::default();
    let pq = (p, q);
    for s in 0..SHARDS {
        let r = shard_bounds(idx.len(), s);
        if r.is_empty() {
            continue;
        }
        total.merge(eval_shard(lv, c, pq, d, &idx[r], w)?);
    }
    Ok(total.finish())
}

/// Refreshes `slot` from `p` in place at SIMD level `lv`, allocating only on
/// the first call.
pub fn refresh_quant(
    lv: Level,
    slot: &mut Option<Quant>,
    p: &Params,
    check_finite: bool,
    active_tables: Option<[&[usize]; 2]>,
) -> Result<(), Error> {
    match slot {
        Some(q) => q.refresh_at(lv, p, check_finite, active_tables),
        None => {
            *slot = Some(Quant::new(p)?);
            Ok(())
        }
    }
}

/// Tracks which card-table rows have ever been non-zero or received gradient,
/// so `Adam::step` and `Quant::refresh_at` skip untouched rows (mathematically
/// exact `0 -> 0`).
pub struct ActiveRows {
    /// Whether the net has keyed card/option tables.
    pub keyed: bool,
    /// Number of dense parameters preceding the tables.
    pub dense_len: usize,
    table_at: [usize; 2],
    table_w: [usize; 2],
    seen: [Vec<bool>; 2],
    /// Active row indices for `[CARDS, OPTS]`.
    pub rows: [Vec<usize>; 2],
    /// Flat parameter ranges covering all active table rows.
    pub active: Vec<Range<usize>>,
}

impl ActiveRows {
    /// Initializes active row tracking by scanning `p`'s tables for non-zero rows.
    pub fn new(p: &Params) -> ActiveRows {
        ActiveRows::from_parts(
            p.dense_len(),
            [p.table_at(0), p.table_at(1)],
            p.dims.tables(),
            &p.data,
        )
    }

    /// Initializes active row tracking from raw layout offsets, `(rows, width)`
    /// table dimensions, and flat parameter data.
    pub fn from_parts(
        dense_len: usize,
        table_at: [usize; 2],
        dims_t: [(usize, usize); 2],
        data: &[f32],
    ) -> ActiveRows {
        let keyed = dims_t[0].0 > 0 || dims_t[1].0 > 0;
        let table_w = [dims_t[0].1, dims_t[1].1];
        let mut seen = [vec![false; dims_t[0].0], vec![false; dims_t[1].0]];
        let mut rows_idx = [Vec::new(), Vec::new()];
        let mut active = Vec::new();
        if !keyed {
            return ActiveRows {
                keyed,
                dense_len,
                table_at,
                table_w,
                seen,
                rows: rows_idx,
                active,
            };
        }
        for (t, &(rows, w)) in dims_t.iter().enumerate() {
            if rows == 0 {
                continue;
            }
            let tbl = &data[table_at[t]..table_at[t] + rows * w];
            for r in 0..rows {
                if tbl[r * w..(r + 1) * w].iter().any(|&v| v != 0.0) {
                    seen[t][r] = true;
                    rows_idx[t].push(r);
                    let start = table_at[t] + r * w;
                    active.push(start..start + w);
                }
            }
        }
        ActiveRows {
            keyed,
            dense_len,
            table_at,
            table_w,
            seen,
            rows: rows_idx,
            active,
        }
    }

    /// Returns the active table row lists for `Quant::refresh_at` when keyed.
    pub fn table_rows(&self) -> Option<[&[usize]; 2]> {
        self.keyed.then_some([&self.rows[0], &self.rows[1]])
    }

    /// Marks the table row starting at `r.start` as active if not yet recorded.
    pub fn note_range(&mut self, r: &Range<usize>) {
        if !self.keyed || r.start < self.dense_len {
            return;
        }
        let t = usize::from(self.table_w[1] > 0 && r.start >= self.table_at[1]);
        let w = self.table_w[t];
        if w == 0 {
            return;
        }
        let row = (r.start - self.table_at[t]) / w;
        if row < self.seen[t].len() && !self.seen[t][row] {
            self.seen[t][row] = true;
            self.rows[t].push(row);
            self.active.push(r.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_infer::mlp::Dims;

    #[test]
    fn sync_barrier_rendezvous_across_threads_and_park_path() {
        for threads in [1usize, 2, 4, 8] {
            let bar = SyncBarrier::new(threads);
            let counter = AtomicUsize::new(0);
            std::thread::scope(|sc| {
                for tid in 0..threads {
                    let (bar, counter) = (&bar, &counter);
                    sc.spawn(move || {
                        for ep in 0..64usize {
                            // Exercise the condvar-park path on epoch 32 by staggering tid 0.
                            if ep == 32 && tid == 0 && threads > 1 {
                                for _ in 0..SPIN_ITERS * 4 {
                                    core::hint::spin_loop();
                                }
                            }
                            counter.fetch_add(1, Ordering::Relaxed);
                            bar.wait();
                            assert_eq!(counter.load(Ordering::Acquire), (ep + 1) * threads);
                            bar.wait();
                        }
                    });
                }
            });
            assert_eq!(counter.load(Ordering::Acquire), 64 * threads);
        }
    }

    #[test]
    fn partition_aligned_and_shard_bounds_cover_exactly() {
        for len in [0usize, 1, 15, 16, 17, 100, 1000, 1024] {
            for threads in [1usize, 3, 4, 7, 8] {
                let parts = partition_aligned(len, threads);
                assert_eq!(parts.len(), threads);
                assert_eq!(parts[0].start, 0);
                assert_eq!(parts[threads - 1].end, len);
                for i in 0..threads {
                    assert!(parts[i].start <= parts[i].end);
                    if parts[i].start < len {
                        assert_eq!(parts[i].start % 16, 0);
                    }
                    if i + 1 < threads {
                        assert_eq!(parts[i].end, parts[i + 1].start);
                    }
                }
            }
            let covered: usize = (0..SHARDS).map(|s| shard_bounds(len, s).len()).sum();
            assert_eq!(covered, len);
        }
    }

    #[test]
    fn active_rows_tracks_initial_and_noted_table_rows() {
        let p_plain = Params::init_of(Dims::V1, 1);
        let mut ar_plain = ActiveRows::new(&p_plain);
        assert!(!ar_plain.keyed);
        assert!(ar_plain.table_rows().is_none());
        ar_plain.note_range(&(0..16));
        assert!(ar_plain.active.is_empty());

        let d = Dims {
            emb: 8,
            hid: 12,
            cards: 16,
            opts: 10,
        };
        let mut p = Params::init_of(d, 2);
        p.table_mut(0)[2 * 8] = 0.5;
        p.table_mut(1)[5 * 12 + 3] = -0.25;
        let mut ar = ActiveRows::new(&p);
        assert_eq!(ar.rows[0], vec![2]);
        assert_eq!(ar.rows[1], vec![5]);
        assert_eq!(ar.active.len(), 2);
        // Dense range and duplicate rows are ignored; new rows in both tables are recorded.
        ar.note_range(&(0..8));
        let c2 = p.table_at(0) + 2 * 8..p.table_at(0) + 3 * 8;
        let c7 = p.table_at(0) + 7 * 8..p.table_at(0) + 8 * 8;
        let o1 = p.table_at(1) + 12..p.table_at(1) + 24;
        ar.note_range(&c2);
        ar.note_range(&c7);
        ar.note_range(&c7);
        ar.note_range(&o1);
        assert_eq!(ar.table_rows(), Some([&[2, 7][..], &[5, 1][..]]));
        assert_eq!(ar.active.len(), 4);
    }
}
