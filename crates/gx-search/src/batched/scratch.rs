//! Persistent scratch buffers reused across leaves and batches in
//! [`super::BatchedSearch::run_model_batched`], avoiding per-leaf and
//! per-batch heap allocations and store forks.
//!
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md);
//! module map in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::Decision;
use gx_encode::facts::CardFacts;
use gx_encode::rows::{Rows2, Rows4};
use gx_encode::view::{Board, Pending as ViewPending, SeatView};
use gx_encode::{Out as EncOut, Schema, SeatEncoder};
use gx_infer::fixed::softmax_q16;
use gx_infer::model::{Heads, LOGIT_SHIFT, Model, Obs, Out as ModelOut, Scratch as InferScratch};

use crate::determinise::{Dv, St};

use super::tree::{ONE_Q16, SEATS};

const STACK_BATCH: usize = 32;

const EMPTY_OBS: Obs<'static> = Obs {
    cells: &[],
    rows: &[],
    options: &[],
    n: 0,
};

#[derive(Clone, Copy)]
struct LeafMeta {
    leaf_id: u64,
    opt_start: usize,
    opt_len: usize,
    n_opts: u16,
    n_leg: usize,
    seat: u8,
    n_seats: usize,
}

#[derive(Clone, Copy)]
pub(super) struct EncodeCfg<'a> {
    pub(super) schema: &'a Schema,
    pub(super) keyed: bool,
    pub(super) facts: Option<&'a CardFacts>,
}

#[derive(Clone, Copy)]
pub(super) struct LeafDecodeCfg {
    pub(super) val_off: usize,
    pub(super) val_len: usize,
    pub(super) pol_off: Option<usize>,
}

/// Persistent scratch buffers reused across all leaves and batches in
/// [`super::BatchedSearch::run_model_batched`], avoiding per-leaf and
/// per-batch heap allocations.
#[derive(Default)]
pub(super) struct ModelBatchScratch {
    cell_stride: usize,
    row_stride: usize,
    out_stride: usize,
    cells: Vec<i32>,
    rows: Vec<u16>,
    options: Vec<i32>,
    out_bufs: Vec<i32>,
    slots: Vec<LeafMeta>,
    shares: Vec<i32>,
    priors_q16: Vec<u16>,
    values: [i64; SEATS],
}

impl ModelBatchScratch {
    pub(super) fn prepare(&mut self, batch: usize, schema: &Schema, out_cells: usize) {
        self.cell_stride = schema.cells();
        self.row_stride = schema.blocks.len();
        self.out_stride = out_cells;
        let need_cells = batch * self.cell_stride;
        if self.cells.len() < need_cells {
            self.cells.resize(need_cells, 0);
        }
        let need_rows = batch * self.row_stride;
        if self.rows.len() < need_rows {
            self.rows.resize(need_rows, 0);
        }
        let need_outs = batch * self.out_stride;
        if self.out_bufs.len() < need_outs {
            self.out_bufs.resize(need_outs, 0);
        }
        let extra = batch.saturating_sub(self.slots.capacity());
        if extra > 0 {
            self.slots.reserve(extra);
        }
        self.reset_batch();
    }

    pub(super) fn reset_batch(&mut self) {
        self.slots.clear();
        self.options.clear();
    }

    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(super) fn priors(&self) -> &[u16] {
        &self.priors_q16
    }

    pub(super) fn values(&self) -> &[i64] {
        &self.values
    }

    pub(super) fn encode_leaf(
        &mut self,
        leaf_id: u64,
        g: &St,
        d: &Dv,
        dec: &Decision,
        leg: &[u32],
        cfg: EncodeCfg<'_>,
    ) {
        let idx = self.slots.len();
        let c_off = idx * self.cell_stride;
        let r_off = idx * self.row_stride;
        let cells = &mut self.cells[c_off..c_off + self.cell_stride];
        let rows = &mut self.rows[r_off..r_off + self.row_stride];
        cells.fill(0);
        rows.fill(0);
        let opt_start = self.options.len();
        let opt_len = cfg.schema.option_cells(leg.len());
        self.options.resize(opt_start + opt_len, 0);
        let options = &mut self.options[opt_start..opt_start + opt_len];

        let chars = Some(gx_view::derive::Buffer::view(d));
        let board = Board::from_ref(g, chars);
        let n_seats = board.seats().min(SEATS);
        let mut view = SeatView::new(board, dec.answerer);
        if let Some(f) = cfg.facts {
            view = view.with_facts(f);
        }
        let mut eo = EncOut { cells, rows };
        let mut pend = ViewPending::of(dec, leg);
        if let Some(f) = cfg.facts {
            pend = pend.with_facts(f);
        }
        let n_opts = if cfg.keyed {
            let _ = Rows4.encode(&view, &mut eo);
            Rows4.encode_options(&view, &pend, options).unwrap_or(0)
        } else {
            let _ = Rows2.encode(&view, &mut eo);
            Rows2.encode_options(&view, &pend, options).unwrap_or(0)
        };
        self.slots.push(LeafMeta {
            leaf_id,
            opt_start,
            opt_len,
            n_opts: n_opts as u16,
            n_leg: leg.len(),
            seat: dec.answerer,
            n_seats,
        });
    }

    pub(super) fn eval_batch(
        &mut self,
        model: &dyn Model,
        want_all: Heads,
        infer_sc: &mut InferScratch,
    ) -> bool {
        let count = self.slots.len();
        let used_out = count * self.out_stride;
        self.out_bufs[..used_out].fill(0);
        if count <= STACK_BATCH {
            self.eval_batch_stack(count, used_out, model, want_all, infer_sc)
        } else {
            self.eval_batch_heap(count, used_out, model, want_all, infer_sc)
        }
    }

    fn eval_batch_stack(
        &mut self,
        count: usize,
        used_out: usize,
        model: &dyn Model,
        want_all: Heads,
        infer_sc: &mut InferScratch,
    ) -> bool {
        let Self {
            cell_stride,
            row_stride,
            out_stride,
            cells,
            rows,
            options,
            out_bufs,
            slots,
            ..
        } = self;
        let strides = (*cell_stride, *row_stride);
        let mut obs = [EMPTY_OBS; STACK_BATCH];
        for (i, slot) in slots.iter().enumerate() {
            obs[i] = obs_for(cells, rows, options, strides, i, slot);
        }
        let mut outs: [ModelOut<'_>; STACK_BATCH] =
            core::array::from_fn(|_| ModelOut { cells: &mut [] });
        if *out_stride > 0 {
            for (dst, chunk) in outs[..count]
                .iter_mut()
                .zip(out_bufs[..used_out].chunks_exact_mut(*out_stride))
            {
                dst.cells = chunk;
            }
        }
        model
            .eval_batch(&obs[..count], want_all, infer_sc, &mut outs[..count])
            .is_ok()
    }

    fn eval_batch_heap(
        &mut self,
        count: usize,
        used_out: usize,
        model: &dyn Model,
        want_all: Heads,
        infer_sc: &mut InferScratch,
    ) -> bool {
        let Self {
            cell_stride,
            row_stride,
            out_stride,
            cells,
            rows,
            options,
            out_bufs,
            slots,
            ..
        } = self;
        let strides = (*cell_stride, *row_stride);
        let obs: Vec<Obs<'_>> = slots
            .iter()
            .enumerate()
            .map(|(i, slot)| obs_for(cells, rows, options, strides, i, slot))
            .collect();
        let mut outs: Vec<ModelOut<'_>> = if *out_stride > 0 {
            out_bufs[..used_out]
                .chunks_exact_mut(*out_stride)
                .map(|cells| ModelOut { cells })
                .collect()
        } else {
            (0..count).map(|_| ModelOut { cells: &mut [] }).collect()
        };
        model
            .eval_batch(&obs, want_all, infer_sc, &mut outs)
            .is_ok()
    }

    pub(super) fn decode_slot(&mut self, idx: usize, ok: bool, cfg: LeafDecodeCfg) -> u64 {
        let meta = self.slots[idx];
        let buf = &self.out_bufs[idx * self.out_stride..(idx + 1) * self.out_stride];
        self.values = [0; SEATS];
        self.priors_q16.clear();
        self.priors_q16.resize(meta.n_leg, 0);
        if ok && meta.n_seats > 0 {
            decode_values(&meta, buf, cfg, &mut self.values);
            decode_priors(&meta, buf, cfg, &mut self.shares, &mut self.priors_q16);
        }
        if self.priors_q16.iter().all(|&p| p == 0) && !self.priors_q16.is_empty() {
            let u = (ONE_Q16 / self.priors_q16.len() as i64).clamp(1, i64::from(u16::MAX)) as u16;
            self.priors_q16.fill(u);
        }
        meta.leaf_id
    }
}

fn obs_for<'a>(
    cells: &'a [i32],
    rows: &'a [u16],
    options: &'a [i32],
    (cell_stride, row_stride): (usize, usize),
    idx: usize,
    slot: &LeafMeta,
) -> Obs<'a> {
    let c_off = idx * cell_stride;
    let r_off = idx * row_stride;
    Obs {
        cells: &cells[c_off..c_off + cell_stride],
        rows: &rows[r_off..r_off + row_stride],
        options: &options[slot.opt_start..slot.opt_start + slot.opt_len],
        n: slot.n_opts,
    }
}

fn decode_values(meta: &LeafMeta, buf: &[i32], cfg: LeafDecodeCfg, values: &mut [i64; SEATS]) {
    for rel in 0..meta.n_seats.min(cfg.val_len) {
        let abs = (usize::from(meta.seat) + rel) % meta.n_seats;
        if abs < SEATS {
            values[abs] = i64::from(buf[cfg.val_off + rel]);
        }
    }
}

fn decode_priors(
    meta: &LeafMeta,
    buf: &[i32],
    cfg: LeafDecodeCfg,
    shares: &mut Vec<i32>,
    priors_q16: &mut [u16],
) {
    let Some(po) = cfg.pol_off else {
        return;
    };
    if meta.n_leg == 0 || usize::from(meta.n_opts) != meta.n_leg {
        return;
    }
    shares.clear();
    shares.resize(meta.n_leg, 0);
    if softmax_q16(&buf[po..po + meta.n_leg], LOGIT_SHIFT, shares).is_ok() {
        for (dst, &sh) in priors_q16.iter_mut().zip(shares.iter()) {
            *dst = sh.clamp(1, i32::from(u16::MAX)) as u16;
        }
    }
}
