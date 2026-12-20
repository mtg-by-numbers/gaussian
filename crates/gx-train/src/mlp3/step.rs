//! Sparse `rows/4` table tracking, dynamic work-stealing shard execution,
//! parallel `sum_slices` dense reduction, and in-place `Mlp3Quant` refresh.

use std::ops::Range;
use std::sync::{RwLock, RwLockReadGuard};

use gx_infer::mlp::dims::{card_row, option_row};
use gx_simd::Level;
use gx_simd::f32 as k;

use crate::batch::SHARDS;
use crate::batch::barrier::{ActiveRows, shard_bounds};
use crate::mlp3::fit::{StepCtx, Worker, run_shard};
use crate::mlp3::fwd::Mlp3Loss;
use crate::mlp3::input::Mlp3Input;
use crate::mlp3::param::{Mlp3Layout, Mlp3Params};
use crate::mlp3::quant::Mlp3Quant;
use crate::{Error, finite};

const REDUCE_STRIP: usize = 1024;
/// Fixed block size for thread-count-invariant `f64` L2 norm accumulation.
pub(crate) const NORM_BLOCK: usize = 256;

pub(crate) fn norm_sq_slice(xs: &[f32]) -> f64 {
    xs.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>()
}

pub(crate) fn norm_sq_blocked(xs: &[f32]) -> f64 {
    xs.chunks(NORM_BLOCK).map(norm_sq_slice).sum::<f64>()
}

/// Partitions `0..total` into `threads` disjoint ranges aligned to `NORM_BLOCK`.
pub(crate) fn partition_blocks(total: usize, threads: usize) -> Vec<Range<usize>> {
    let n_blocks = total.div_ceil(NORM_BLOCK);
    let mut out = Vec::with_capacity(threads);
    for t in 0..threads {
        let b0 = (t * n_blocks) / threads;
        let b1 = ((t + 1) * n_blocks) / threads;
        out.push((b0 * NORM_BLOCK).min(total)..(b1 * NORM_BLOCK).min(total));
    }
    out
}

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

pub(crate) fn reduce_dense_chunk(
    lv: Level,
    (n, lo_base, uniform, inv, need_norm): (usize, usize, bool, f32, bool),
    guards: &[RwLockReadGuard<'_, ShardSlot>],
    out: &mut [f32],
    block_sq: &mut Vec<f64>,
) -> bool {
    let (mut act, mut n_act) = ([0usize; SHARDS], 0usize);
    for s in 0..SHARDS {
        if !shard_bounds(n, s).is_empty() {
            (act[n_act], n_act) = (s, n_act + 1);
        }
    }
    let mut srcs: [&[f32]; SHARDS] = [&[]; SHARDS];
    block_sq.clear();
    let (mut bad_g, mut off) = (false, 0usize);
    while off < out.len() {
        let len = (out.len() - off).min(REDUCE_STRIP);
        let (lo, hi) = (lo_base + off, lo_base + off + len);
        for (dst, &s) in srcs[..n_act].iter_mut().zip(&act[..n_act]) {
            *dst = &guards[s].g.data[lo..hi];
        }
        let dst = &mut out[off..off + len];
        let _ = k::sum_slices(lv, dst, &srcs[..n_act], false);
        if uniform {
            k::scale(lv, inv, dst);
        }
        for blk in dst.chunks(NORM_BLOCK) {
            bad_g |= blk.iter().any(|v| !v.is_finite());
            if need_norm {
                block_sq.push(norm_sq_slice(blk));
            }
        }
        off += len;
    }
    bad_g
}

pub(crate) fn add_touched(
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

pub(crate) fn finish_touched(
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
