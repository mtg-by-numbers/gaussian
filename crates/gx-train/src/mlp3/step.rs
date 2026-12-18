//! Sparse `rows/4` table tracking, dynamic work-stealing shard execution,
//! parallel `sum_slices` dense reduction, and in-place `Mlp3Quant` refresh.

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{RwLock, RwLockReadGuard};

use gx_infer::mlp::dims::{card_row, option_row};
use gx_simd::Level;
use gx_simd::f32 as k;

use crate::batch::SHARDS;
use crate::batch::barrier::{ActiveRows, SyncBarrier, partition_aligned, shard_bounds};
use crate::mlp3::fit::{StepCtx, Worker, run_shard};
use crate::mlp3::fwd::Mlp3Loss;
use crate::mlp3::input::Mlp3Input;
use crate::mlp3::param::{Mlp3Layout, Mlp3Params};
use crate::mlp3::quant::Mlp3Quant;
use crate::{Error, finite};

const REDUCE_STRIP: usize = 1024;

#[derive(Clone, Default)]
pub(crate) struct Mlp3Touched(pub(crate) Vec<Range<usize>>);

impl Mlp3Touched {
    pub(crate) fn clear_tables(&mut self, g: &mut Mlp3Params) {
        for r in self.0.drain(..) {
            g.data[r].fill(0.0);
        }
    }

    pub(crate) fn note(&mut self, l: Mlp3Layout, x: &Mlp3Input) {
        let (cards, opts) = (l.cfg.cards as usize, l.cfg.opts as usize);
        if cards > 0 {
            let (b, w) = (l.card_table.off, l.cfg.d_obj);
            let rows = x.keys.iter().filter_map(|&k| card_row(k, cards));
            self.0.extend(rows.map(|r| b + r * w..b + (r + 1) * w));
        }
        if opts > 0 {
            let (b, w) = (l.opt_table.off, l.cfg.d_opt);
            let rows = x
                .opt_keys
                .iter()
                .filter_map(|&(k, v)| option_row(k, v, opts));
            self.0.extend(rows.map(|r| b + r * w..b + (r + 1) * w));
        }
    }

    pub(crate) fn finish(&mut self) {
        if !self.0.is_empty() {
            self.0.sort_unstable_by_key(|r| r.start);
            self.0.dedup();
        }
    }
}

pub(crate) struct ShardSlot {
    pub(crate) g: Mlp3Params,
    pub(crate) touched: Mlp3Touched,
    pub(crate) loss: Mlp3Loss,
    pub(crate) err: Option<Error>,
}

pub(crate) fn check_ranges_finite(
    what: &'static str,
    data: &[f32],
    ranges: &[Range<usize>],
) -> Result<(), Error> {
    for r in ranges {
        if let Err(Error::NonFinite { what, index }) = finite(what, &data[r.clone()]) {
            return Err(Error::NonFinite {
                what,
                index: r.start + index,
            });
        }
    }
    Ok(())
}

pub(crate) fn refresh_quant_slot(
    lv: Level,
    slot: &mut Option<Mlp3Quant>,
    p: &Mlp3Params,
    active: &ActiveRows,
) -> Result<(), Error> {
    if let Some(q) = slot {
        return q.refresh_at(lv, p, false, active.table_rows());
    }
    *slot = Some(Mlp3Quant::new(p)?);
    Ok(())
}

fn reduce_dense_chunk(
    lv: Level,
    (n, lo_base, uniform, inv): (usize, usize, bool, f32),
    guards: &[RwLockReadGuard<'_, ShardSlot>],
    out: &mut [f32],
) {
    let (mut act, mut n_act) = ([0usize; SHARDS], 0usize);
    for s in 0..SHARDS {
        if !shard_bounds(n, s).is_empty() {
            (act[n_act], n_act) = (s, n_act + 1);
        }
    }
    let mut srcs: [&[f32]; SHARDS] = [&[]; SHARDS];
    let mut off = 0usize;
    while off < out.len() {
        let len = (out.len() - off).min(REDUCE_STRIP);
        let (lo, hi) = (lo_base + off, lo_base + off + len);
        for (dst, &s) in srcs[..n_act].iter_mut().zip(&act[..n_act]) {
            *dst = &guards[s].g.data[lo..hi];
        }
        let _ = k::sum_slices(lv, &mut out[off..off + len], &srcs[..n_act], false);
        if uniform {
            k::scale(lv, inv, &mut out[off..off + len]);
        }
        off += len;
    }
}

fn add_touched(
    lv: Level,
    src: &Mlp3Params,
    ranges: &[Range<usize>],
    (grad, grad_touched, active): (&mut Mlp3Params, &mut Vec<Range<usize>>, &mut ActiveRows),
) -> Result<(), Error> {
    for r in ranges {
        k::axpy(lv, 1.0, &src.data[r.clone()], &mut grad.data[r.clone()])?;
        grad_touched.push(r.clone());
        active.note_range(r);
    }
    Ok(())
}

fn finish_touched(
    lv: Level,
    (uniform, inv): (bool, f32),
    (grad, grad_touched, active): (&mut Mlp3Params, &mut Vec<Range<usize>>, &ActiveRows),
) {
    if active.keyed {
        grad_touched.sort_unstable_by_key(|r| r.start);
        grad_touched.dedup();
        if uniform {
            grad_touched
                .iter()
                .for_each(|r| k::scale(lv, inv, &mut grad.data[r.clone()]));
        }
    }
}

pub(crate) fn run_serial_step(
    x: StepCtx<'_>,
    batch: &[usize],
    (uniform, inv): (bool, f32),
    (slot, wk): (&RwLock<ShardSlot>, &mut Worker),
    dst: (&mut Mlp3Params, &mut Vec<Range<usize>>, &mut ActiveRows),
) -> Result<Mlp3Loss, Error> {
    let (n, dense_len) = (batch.len(), x.p.layout.dense_len);
    dst.0.data[..dense_len].fill(0.0);
    let mut tot = Mlp3Loss::default();
    let mut s0 = slot.write().expect("shard write");
    let ShardSlot { g, touched, .. } = &mut *s0;
    for s in 0..SHARDS {
        let sl = &batch[shard_bounds(n, s)];
        if sl.is_empty() {
            continue;
        }
        tot.add_assign(run_shard(x, sl, g, touched, wk)?);
        k::axpy(
            x.lv,
            1.0,
            &g.data[..dense_len],
            &mut dst.0.data[..dense_len],
        )?;
        add_touched(x.lv, g, &touched.0, (dst.0, dst.1, dst.2))?;
    }
    if uniform {
        k::scale(x.lv, inv, &mut dst.0.data[..dense_len]);
    }
    finish_touched(x.lv, (uniform, inv), (dst.0, dst.1, dst.2));
    Ok(tot)
}

fn finish_tables(
    lv: Level,
    (n, uniform, inv): (usize, bool, f32),
    shards: &[RwLock<ShardSlot>],
    dst: (&mut Mlp3Params, &mut Vec<Range<usize>>, &mut ActiveRows),
) -> Result<Mlp3Loss, Error> {
    let (mut total, mut first_err) = (Mlp3Loss::default(), None);
    for (s, lock) in shards.iter().enumerate() {
        let slot = lock.read().expect("shard read");
        first_err = first_err.or(slot.err);
        if first_err.is_none() && !shard_bounds(n, s).is_empty() {
            total.add_assign(slot.loss);
            add_touched(lv, &slot.g, &slot.touched.0, (dst.0, dst.1, dst.2))?;
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    finish_touched(lv, (uniform, inv), (dst.0, dst.1, dst.2));
    Ok(total)
}

pub(crate) fn run_par_step(
    x: StepCtx<'_>,
    batch: &[usize],
    (th, uniform, inv): (usize, bool, f32),
    (shards, workers): (&[RwLock<ShardSlot>], &mut [Worker]),
    dst: (&mut Mlp3Params, &mut Vec<Range<usize>>, &mut ActiveRows),
) -> Result<Mlp3Loss, Error> {
    let (n, dense_len) = (batch.len(), x.p.layout.dense_len);
    let (next_s, bar, parts) = (
        AtomicUsize::new(0),
        SyncBarrier::new(th),
        partition_aligned(dense_len, th),
    );
    let mut rest = &mut dst.0.data[..dense_len];
    std::thread::scope(|sc| {
        for (wk, r) in workers[..th].iter_mut().zip(&parts) {
            let (g_ch, tail) = core::mem::take(&mut rest).split_at_mut(r.len());
            rest = tail;
            let (next_s, bar, lo_base) = (&next_s, &bar, r.start);
            sc.spawn(move || {
                while let s @ 0..SHARDS = next_s.fetch_add(1, Ordering::Relaxed) {
                    let mut slot = shards[s].write().expect("shard write");
                    (slot.err, slot.loss) = (None, Mlp3Loss::default());
                    let sl = &batch[shard_bounds(n, s)];
                    if !sl.is_empty() {
                        let ShardSlot { g, touched, .. } = &mut *slot;
                        match run_shard(x, sl, g, touched, wk) {
                            Ok(l) => slot.loss = l,
                            Err(e) => slot.err = Some(e),
                        }
                    }
                }
                bar.wait();
                let guards: Vec<_> = shards
                    .iter()
                    .map(|s| s.read().expect("shard read"))
                    .collect();
                if guards.iter().all(|g| g.err.is_none()) {
                    reduce_dense_chunk(x.lv, (n, lo_base, uniform, inv), &guards, g_ch);
                }
            });
        }
    });
    finish_tables(x.lv, (n, uniform, inv), shards, dst)
}
