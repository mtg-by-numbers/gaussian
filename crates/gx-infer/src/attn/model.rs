//! `attn/1`'s forward pass and [`Attn`], the [`Model`] implementation.

use std::sync::Arc;

use gx_encode::SeatView;
use gx_encode::facts::CardFacts;
use gx_encode::rows::ROWS_2;
use gx_encode::rows::v3::{
    EncodedV3, GAME3_DIM, NO_OBJ, NO_SEAT, OBJ3_DIM, OPT3_DIM, OutV3, SEAT3_DIM, SEATS3,
    encode_obs_v3, encode_view_v3_with, expand_objs_cardlib_obs, expand_objs_cardlib_view,
};
use gx_encode::view::Pending;
use gx_simd::{Level, ShapeError, pool_max, pool_sum};

use crate::attn::stage1::{MAX_OBJS, Stage1Bufs, weighted_sum_8, weighted_sum_8_packed};
use crate::attn::{Cfg, FRONT_CARDLIB, FRONT_NO_FACTS, LayerNorm, requant_i8};
use crate::fixed::{softmax_q16, softmax_q16_with_scratch};
use crate::mlp::Dense;
use crate::model::{
    EvalError, Heads, LOGIT_SHIFT, Model, ModelInfo, OBJ_CACHE_SCORES, Obs, Out, Scratch,
    equal_shares,
};

const MAX_SEATS: usize = SEATS3;
const MAX_OPTS: usize = ROWS_2.options.rows.max();

/// All weight layers of an `attn/1` model.
#[derive(Clone, Debug)]
pub struct Layers {
    /// Model dimensions and attention softmax shift.
    pub cfg: Cfg,
    /// Object input projection: `72 -> d` (`u7`).
    pub obj_in: Dense,
    /// Learned latent queries `Q`: `K * d` (`i8` in `-127..=127`).
    pub latents: Vec<i8>,
    /// Key projection: `d -> d` (signed `i8`).
    pub k_proj: Dense,
    /// Value projection: `d -> d` (`u7`).
    pub v_proj: Dense,
    /// Attention output projection: `d -> d` (signed `i8`).
    pub o_proj: Dense,
    /// Post-attention residual LayerNorm (`d`).
    pub ln_attn: LayerNorm,
    /// Latent FFN expand: `d -> 2*d` (`u7`, ReLU).
    pub ffn1: Dense,
    /// Latent FFN contract: `2*d -> d` (signed `i8`).
    pub ffn2: Dense,
    /// Post-FFN residual LayerNorm (`d`).
    pub ln_ffn: LayerNorm,
    /// Per-seat encoder: `28 -> d_seat` (`u7`).
    pub seat_enc: Dense,
    /// Trunk layer 1: `8 + 2*d_seat + K*d -> h_trunk` (`u7`, ReLU).
    pub trunk1: Dense,
    /// Trunk LayerNorm (`h_trunk`).
    pub ln_trunk: LayerNorm,
    /// Trunk layer 2: `h_trunk -> h_trunk` (`u7`, ReLU, residual `+ t1`).
    pub trunk2: Dense,
    /// Per-seat value logit: `h_trunk -> 1` (`softmax_q16` at `val_head.shift`).
    pub val_head: Dense,
    /// Option encoder: `32 + 3*d -> d_opt` (`u7`).
    pub opt_in: Dense,
    /// Context-conditioned option hidden: `3*d_opt + h_trunk -> d_pol` (`u7`).
    pub pol1: Dense,
    /// Option logit: `d_pol -> 1` (rescaled by `pol2.shift` to `LOGIT_SHIFT`).
    pub pol2: Dense,
}

/// An `attn/1` Perceiver/ISAB model.
pub struct Attn {
    info: ModelInfo,
    level: Level,
    l: Layers,
    value: usize,
    policy: Option<usize>,
    facts: Option<Arc<CardFacts>>,
}

/// Computes the scratch byte count required for `cfg` at default `rows/3` width.
pub fn scratch_bytes(c: &Cfg) -> usize {
    scratch_bytes_for(c, OBJ3_DIM)
}

/// Computes the scratch byte count required for `cfg` at object row width `obj_w`.
pub fn scratch_bytes_for(c: &Cfg, obj_w: usize) -> usize {
    let d = c.d_model;
    let k = c.k_latents;
    let ds = c.d_seat;
    let ht = c.h_trunk;
    let do_ = c.d_opt;
    let dp = c.d_pol;

    let bytes = MAX_SEATS * SEAT3_DIM
        + Stage1Bufs::scratch_bytes(d, obj_w)
        + MAX_OBJS
        + MAX_OPTS * OPT3_DIM
        + k * d // attn_out
        + k * d // o_bytes / ffn2_bytes (reused)
        + k * d // lat1
        + k * 2 * d // ffn_h
        + k * d // lat2
        + MAX_SEATS * ds // seat_emb
        + ds // seat_ctx
        + MAX_SEATS * c.trunk_in() // trunk_in
        + MAX_SEATS * ht // t1
        + MAX_SEATS * ht // t2
        + MAX_OPTS * c.opt_in() // opt_in
        + MAX_OPTS * do_ // opt_emb
        + MAX_OPTS // opt_groups
        + do_ // opt_max
        + do_ // opt_mean
        + MAX_OPTS * c.pol1_in() // pol1_in
        + MAX_OPTS * dp; // pol1_h
    bytes
}

/// Computes the `i32` scratch cell count required for `cfg`.
pub fn scratch_cells(c: &Cfg) -> usize {
    let d = c.d_model;
    let ds = c.d_seat;
    let ht = c.h_trunk;
    let do_ = c.d_opt;
    let dp = c.d_pol;
    let k = c.k_latents;
    let acc_len = (MAX_OBJS * d)
        .max(k * 2 * d)
        .max(MAX_SEATS * ht)
        .max(MAX_OPTS * do_)
        .max(MAX_OPTS * dp);
    let cells = acc_len
        + OBJ_CACHE_SCORES * MAX_OBJS // scores_hk
        + MAX_OBJS // scores
        + MAX_OBJS // weights
        + d.max(ht) // ln_tmp
        + ds // seat_sum
        + MAX_SEATS // val_logits
        + do_; // opt_sum

    cells
}

#[inline]
fn take<'a, T>(rest: &mut &'a mut [T], n: usize) -> &'a mut [T] {
    let (a, b) = core::mem::take(rest).split_at_mut(n);
    *rest = b;
    a
}

#[inline]
fn k_err<T>(r: Result<T, ShapeError>) -> Result<T, EvalError> {
    r.map_err(|_| EvalError::Obs)
}

struct Work<'s> {
    seats_u7: &'s mut [u8],
    s1: Stage1Bufs<'s>,
    groups: &'s mut [u8],
    opts_u7: &'s mut [u8],
    attn_out: &'s mut [u8],
    res_i8: &'s mut [u8],
    lat1: &'s mut [u8],
    ffn_h: &'s mut [u8],
    lat2: &'s mut [u8],
    seat_emb: &'s mut [u8],
    seat_ctx: &'s mut [u8],
    trunk_in: &'s mut [u8],
    t1: &'s mut [u8],
    t2: &'s mut [u8],
    opt_in: &'s mut [u8],
    opt_emb: &'s mut [u8],
    opt_groups: &'s mut [u8],
    opt_max: &'s mut [u8],
    opt_mean: &'s mut [u8],
    pol1_in: &'s mut [u8],
    pol1_h: &'s mut [u8],
    acc: &'s mut [i32],
    scores_hk: &'s mut [i32],
    scores: &'s mut [i32],
    weights: &'s mut [i32],
    ln_tmp: &'s mut [i32],
    seat_sum: &'s mut [i32],
    val_logits: &'s mut [i32],
    opt_sum: &'s mut [i32],
    opt_refs: &'s mut [[u16; 3]],
    opt_seats: &'s mut [[u8; 2]],
}

impl<'s> Work<'s> {
    fn new(s: &'s mut Scratch, c: &Cfg, obj_w: usize) -> Work<'s> {
        let (mut cells, mut bytes, obj_cache, opt_refs, opt_seats) = s.parts_with_cache();
        let d = c.d_model;
        let k = c.k_latents;
        let ds = c.d_seat;
        let ht = c.h_trunk;
        let do_ = c.d_opt;
        let dp = c.d_pol;
        let acc_len = (MAX_OBJS * d)
            .max(k * 2 * d)
            .max(MAX_SEATS * ht)
            .max(MAX_OPTS * do_)
            .max(MAX_OPTS * dp);

        Work {
            seats_u7: take(&mut bytes, MAX_SEATS * SEAT3_DIM),
            s1: Stage1Bufs::take(&mut bytes, obj_cache, d, obj_w),
            groups: take(&mut bytes, MAX_OBJS),
            opts_u7: take(&mut bytes, MAX_OPTS * OPT3_DIM),
            attn_out: take(&mut bytes, k * d),
            res_i8: take(&mut bytes, k * d),
            lat1: take(&mut bytes, k * d),
            ffn_h: take(&mut bytes, k * 2 * d),
            lat2: take(&mut bytes, k * d),
            seat_emb: take(&mut bytes, MAX_SEATS * ds),
            seat_ctx: take(&mut bytes, ds),
            trunk_in: take(&mut bytes, MAX_SEATS * c.trunk_in()),
            t1: take(&mut bytes, MAX_SEATS * ht),
            t2: take(&mut bytes, MAX_SEATS * ht),
            opt_in: take(&mut bytes, MAX_OPTS * c.opt_in()),
            opt_emb: take(&mut bytes, MAX_OPTS * do_),
            opt_groups: take(&mut bytes, MAX_OPTS),
            opt_max: take(&mut bytes, do_),
            opt_mean: take(&mut bytes, do_),
            pol1_in: take(&mut bytes, MAX_OPTS * c.pol1_in()),
            pol1_h: take(&mut bytes, MAX_OPTS * dp),
            acc: take(&mut cells, acc_len),
            scores_hk: take(&mut cells, OBJ_CACHE_SCORES * MAX_OBJS),
            scores: take(&mut cells, MAX_OBJS),
            weights: take(&mut cells, MAX_OBJS),
            ln_tmp: take(&mut cells, d.max(ht)),
            seat_sum: take(&mut cells, ds),
            val_logits: take(&mut cells, MAX_SEATS),
            opt_sum: take(&mut cells, do_),
            opt_refs,
            opt_seats,
        }
    }
}

#[inline]
fn rescale_policy_logits(out_pol: &mut [i32], shift: u8) {
    if shift == 0 || shift == LOGIT_SHIFT {
        return;
    }
    if shift < LOGIT_SHIFT {
        let up = LOGIT_SHIFT - shift;
        for z in out_pol.iter_mut() {
            *z = (i64::from(*z) << up).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        }
    } else {
        let down = shift - LOGIT_SHIFT;
        for z in out_pol.iter_mut() {
            *z >>= down;
        }
    }
}

impl Attn {
    /// Builds an `attn/1` model from `info` and `l`, running kernels at `level`.
    pub fn new(
        mut info: ModelInfo,
        l: Layers,
        value: usize,
        policy: Option<usize>,
        level: Level,
    ) -> Attn {
        info.scratch = scratch_cells(&l.cfg) as u32;
        info.scratch_bytes = scratch_bytes_for(&l.cfg, l.obj_in.k) as u32;
        Attn {
            info,
            level,
            l,
            value,
            policy,
            facts: None,
        }
    }

    /// Attaches fallback [`CardFacts`] used by `eval` (and by `eval_view` when
    /// neither `SeatView` nor `Pending` carries facts).
    #[must_use]
    pub fn with_facts(mut self, facts: Arc<CardFacts>) -> Self {
        self.facts = Some(facts);
        self
    }

    /// Whether the net was trained on card facts; without them it reads none.
    fn reads_facts(&self) -> bool {
        self.info.front != FRONT_NO_FACTS
    }

    /// Whether the net appends a frozen 64D card-library vector to each object row.
    fn uses_cardlib(&self) -> bool {
        self.info.front == FRONT_CARDLIB
    }

    /// The model's configuration.
    pub fn cfg(&self) -> Cfg {
        self.l.cfg
    }

    /// The model's layers.
    pub fn layers(&self) -> &Layers {
        &self.l
    }

    fn seats(&self) -> usize {
        usize::from(self.info.heads[self.value].len)
    }

    /// Perceiver / ISAB object encoder: `objs_u7 (N x 72)` -> `lat2 (K x d)`.
    fn encode_board(
        &self,
        n_obj: usize,
        want_emb: bool,
        w: &mut Work<'_>,
    ) -> Result<(), EvalError> {
        if n_obj == 0 {
            self.latents_only(w);
        } else {
            self.cross_attend(n_obj, want_emb, w)?;
        }
        self.latent_ffn(w)
    }

    /// No objects: each latent is its own LayerNormed query row.
    fn latents_only(&self, w: &mut Work<'_>) {
        let l = &self.l;
        let (k, d) = (l.cfg.k_latents, l.cfg.d_model);
        for ki in 0..k {
            let q_row = &l.latents[ki * d..(ki + 1) * d];
            for (dst, &q) in w.ln_tmp[..d].iter_mut().zip(q_row) {
                *dst = i32::from(q);
            }
            l.ln_attn
                .apply(&w.ln_tmp[..d], &mut w.lat1[ki * d..(ki + 1) * d]);
        }
    }

    /// Cross-attention of the latents over `n_obj` object rows, then the
    /// output projection, residual and LayerNorm into `lat1`.
    fn cross_attend(
        &self,
        n_obj: usize,
        want_emb: bool,
        w: &mut Work<'_>,
    ) -> Result<(), EvalError> {
        let lv = self.level;
        let l = &self.l;
        let c = l.cfg;
        let (k, d, heads, d_head) = (c.k_latents, c.d_model, c.n_heads, c.d_head());
        let cached = w.s1.encode(
            lv,
            self.info.digest,
            l,
            (n_obj, want_emb),
            (w.acc, w.scores_hk),
        )?;

        for h in 0..heads {
            let off = h * d_head;
            for ki in 0..k {
                let sc = if cached {
                    let hk = h * k + ki;
                    &w.scores_hk[hk * n_obj..(hk + 1) * n_obj]
                } else {
                    let q_slice = &l.latents[ki * d + off..ki * d + off + d_head];
                    for n in 0..n_obj {
                        let k_slice = &w.s1.k_obj[n * d + off..n * d + off + d_head];
                        let mut dot: i32 = 0;
                        for j in 0..d_head {
                            dot += i32::from(q_slice[j]) * i32::from(k_slice[j] as i8);
                        }
                        w.scores[n] = dot;
                    }
                    &w.scores[..n_obj]
                };
                k_err(softmax_q16_with_scratch(
                    sc,
                    c.attn_shift,
                    &mut w.weights[..n_obj],
                    &mut w.acc[..n_obj],
                ))?;
                let dst = &mut w.attn_out[ki * d + off..ki * d + off + d_head];
                if cached && heads == 4 && d_head == 8 {
                    let v_head = &w.s1.v_obj[h * n_obj * 8..(h + 1) * n_obj * 8];
                    weighted_sum_8_packed(&w.weights[..n_obj], v_head, dst);
                } else if d_head == 8 {
                    weighted_sum_8(&w.weights[..n_obj], w.s1.v_obj, d, off, dst);
                } else {
                    // Row-major i32 accumulation over `v_obj` (contiguous reads,
                    // skips zero-weight objects; `sum(weights) == 65_536` and
                    // `v_obj: u8` so `sum <= 16.7M < 2^24`, bit-exact with i64).
                    let acc_h = &mut w.acc[..d_head];
                    acc_h.fill(0);
                    for n in 0..n_obj {
                        let wn = w.weights[n];
                        if wn == 0 {
                            continue;
                        }
                        let v_row = &w.s1.v_obj[n * d + off..n * d + off + d_head];
                        for (a, &v) in acc_h.iter_mut().zip(v_row) {
                            *a += wn * i32::from(v);
                        }
                    }
                    for (o, &s) in dst.iter_mut().zip(acc_h.iter()) {
                        *o = ((s + 32_768) >> 16).clamp(0, 127) as u8;
                    }
                }
            }
        }

        k_err(
            l.o_proj
                .acc(lv, &w.attn_out[..k * d], k, &mut w.acc[..k * d]),
        )?;
        requant_i8(
            &w.acc[..k * d],
            l.o_proj.mult,
            l.o_proj.shift,
            &mut w.res_i8[..k * d],
        );
        for ki in 0..k {
            let base = ki * d;
            for j in 0..d {
                w.ln_tmp[j] = i32::from(l.latents[base + j]) + i32::from(w.res_i8[base + j] as i8);
            }
            l.ln_attn.apply(&w.ln_tmp[..d], &mut w.lat1[base..base + d]);
        }
        Ok(())
    }

    /// Latent FFN: d -> 2*d -> d + residual + LayerNorm, `lat1` into `lat2`.
    fn latent_ffn(&self, w: &mut Work<'_>) -> Result<(), EvalError> {
        let lv = self.level;
        let l = &self.l;
        let (k, d) = (l.cfg.k_latents, l.cfg.d_model);
        k_err(l.ffn1.act(
            lv,
            &w.lat1[..k * d],
            k,
            &mut w.acc[..k * 2 * d],
            &mut w.ffn_h[..k * 2 * d],
        ))?;
        k_err(
            l.ffn2
                .acc(lv, &w.ffn_h[..k * 2 * d], k, &mut w.acc[..k * d]),
        )?;
        requant_i8(
            &w.acc[..k * d],
            l.ffn2.mult,
            l.ffn2.shift,
            &mut w.res_i8[..k * d],
        );
        for ki in 0..k {
            let base = ki * d;
            for j in 0..d {
                w.ln_tmp[j] = i32::from(w.lat1[base + j]) + i32::from(w.res_i8[base + j] as i8);
            }
            l.ln_ffn.apply(&w.ln_tmp[..d], &mut w.lat2[base..base + d]);
        }
        Ok(())
    }

    /// Seat-equivariant trunk + value head. Returns `m` (number of encoded seats).
    fn eval_trunk_and_value(
        &self,
        game: &[u8; GAME3_DIM],
        n_seats: usize,
        want: Heads,
        w: &mut Work<'_>,
        out: &mut Out<'_>,
    ) -> Result<usize, EvalError> {
        let lv = self.level;
        let l = &self.l;
        let c = l.cfg;
        let (ds, ht, lat_len) = (c.d_seat, c.h_trunk, c.k_latents * c.d_model);
        let tin = c.trunk_in();
        let m = n_seats.min(self.seats());

        if m > 0 {
            k_err(l.seat_enc.act(
                lv,
                &w.seats_u7[..m * SEAT3_DIM],
                m,
                &mut w.acc[..m * ds],
                &mut w.seat_emb[..m * ds],
            ))?;
            w.seat_sum[..ds].fill(0);
            for r in 0..m {
                let row = &w.seat_emb[r * ds..(r + 1) * ds];
                for (sum, &val) in w.seat_sum[..ds].iter_mut().zip(row) {
                    *sum += i32::from(val);
                }
            }
            let m_i32 = m as i32;
            let half = m_i32 / 2;
            for j in 0..ds {
                w.seat_ctx[j] = ((w.seat_sum[j] + half) / m_i32).clamp(0, 127) as u8;
            }
            for r in 0..m {
                let dst = &mut w.trunk_in[r * tin..(r + 1) * tin];
                dst[..GAME3_DIM].copy_from_slice(game);
                dst[GAME3_DIM..GAME3_DIM + ds].copy_from_slice(&w.seat_emb[r * ds..(r + 1) * ds]);
                dst[GAME3_DIM + ds..GAME3_DIM + 2 * ds].copy_from_slice(&w.seat_ctx[..ds]);
                dst[GAME3_DIM + 2 * ds..].copy_from_slice(&w.lat2[..lat_len]);
            }
            k_err(l.trunk1.act(
                lv,
                &w.trunk_in[..m * tin],
                m,
                &mut w.acc[..m * ht],
                &mut w.t1[..m * ht],
            ))?;
            for r in 0..m {
                let base = r * ht;
                for j in 0..ht {
                    w.ln_tmp[j] = i32::from(w.t1[base + j]);
                }
                l.ln_trunk
                    .apply(&w.ln_tmp[..ht], &mut w.t1[base..base + ht]);
            }
            k_err(l.trunk2.act(
                lv,
                &w.t1[..m * ht],
                m,
                &mut w.acc[..m * ht],
                &mut w.t2[..m * ht],
            ))?;
            for i in 0..m * ht {
                w.t2[i] = (u16::from(w.t1[i]) + u16::from(w.t2[i])).min(127) as u8;
            }
        }

        if want.has(self.value) {
            let (at, len) = (self.info.offset(self.value), self.seats());
            let dst = &mut out.cells[at..at + len];
            dst.fill(0);
            if m == 0 {
                equal_shares(dst);
            } else {
                k_err(
                    l.val_head
                        .acc(lv, &w.t2[..m * ht], m, &mut w.val_logits[..m]),
                )?;
                k_err(softmax_q16(
                    &w.val_logits[..m],
                    l.val_head.shift,
                    &mut dst[..m],
                ))?;
            }
        }
        Ok(m)
    }

    /// Context-conditioned option policy head (`opt_ctx`).
    fn eval_policy(
        &self,
        enc: EncodedV3,
        m_seats: usize,
        want: Heads,
        w: &mut Work<'_>,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        let Some(pol) = self.policy.filter(|&p| want.has(p)) else {
            return Ok(());
        };
        let n_opts = enc.options;
        if n_opts == 0 {
            return Ok(());
        }
        let lv = self.level;
        let l = &self.l;
        let c = l.cfg;
        let (d, ht, do_, dp) = (c.d_model, c.h_trunk, c.d_opt, c.d_pol);
        let opt_in_w = c.opt_in();
        let pol1_in_w = c.pol1_in();

        for (j, ref_row) in w.opt_refs.iter().enumerate().take(n_opts) {
            let dst = &mut w.opt_in[j * opt_in_w..(j + 1) * opt_in_w];
            dst[..OPT3_DIM].copy_from_slice(&w.opts_u7[j * OPT3_DIM..(j + 1) * OPT3_DIM]);
            for (slot, &oi) in ref_row.iter().enumerate() {
                let slice = &mut dst[OPT3_DIM + slot * d..OPT3_DIM + (slot + 1) * d];
                if oi != NO_OBJ && usize::from(oi) < enc.objects {
                    let idx = usize::from(oi);
                    slice.copy_from_slice(&w.s1.obj_emb[idx * d..(idx + 1) * d]);
                } else {
                    slice.fill(0);
                }
            }
        }

        k_err(l.opt_in.act(
            lv,
            &w.opt_in[..n_opts * opt_in_w],
            n_opts,
            &mut w.acc[..n_opts * do_],
            &mut w.opt_emb[..n_opts * do_],
        ))?;

        w.opt_groups[..n_opts].fill(0);
        k_err(pool_sum(
            lv,
            &w.opt_emb[..n_opts * do_],
            do_,
            &w.opt_groups[..n_opts],
            &mut w.opt_sum[..do_],
        ))?;
        k_err(pool_max(
            lv,
            &w.opt_emb[..n_opts * do_],
            do_,
            &w.opt_groups[..n_opts],
            &mut w.opt_max[..do_],
        ))?;
        let m_i32 = n_opts as i32;
        let half = m_i32 / 2;
        for j in 0..do_ {
            w.opt_mean[j] = ((w.opt_sum[j] + half) / m_i32).clamp(0, 127) as u8;
        }

        let viewer_row = w.opt_seats[0][1];
        let has_viewer = viewer_row != NO_SEAT && usize::from(viewer_row) < m_seats;
        let v_off = usize::from(viewer_row) * ht;

        for j in 0..n_opts {
            let dst = &mut w.pol1_in[j * pol1_in_w..(j + 1) * pol1_in_w];
            dst[..do_].copy_from_slice(&w.opt_emb[j * do_..(j + 1) * do_]);
            if has_viewer {
                dst[do_..do_ + ht].copy_from_slice(&w.t2[v_off..v_off + ht]);
            } else {
                dst[do_..do_ + ht].fill(0);
            }
            dst[do_ + ht..2 * do_ + ht].copy_from_slice(&w.opt_mean[..do_]);
            dst[2 * do_ + ht..3 * do_ + ht].copy_from_slice(&w.opt_max[..do_]);
        }

        k_err(l.pol1.act(
            lv,
            &w.pol1_in[..n_opts * pol1_in_w],
            n_opts,
            &mut w.acc[..n_opts * dp],
            &mut w.pol1_h[..n_opts * dp],
        ))?;
        let at = self.info.offset(pol);
        let out_pol = &mut out.cells[at..at + n_opts];
        k_err(l.pol2.acc(lv, &w.pol1_h[..n_opts * dp], n_opts, out_pol))?;
        rescale_policy_logits(out_pol, l.pol2.shift);
        Ok(())
    }

    fn forward(
        &self,
        game: &[u8; GAME3_DIM],
        enc: EncodedV3,
        want: Heads,
        w: &mut Work<'_>,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        let want_emb = enc.options > 0 && self.policy.is_some_and(|pol| want.has(pol));
        self.encode_board(enc.objects, want_emb, w)?;
        let m_seats = self.eval_trunk_and_value(game, enc.seats, want, w, out)?;
        self.eval_policy(enc, m_seats, want, w, out)
    }

    fn eval_view_impl(
        &self,
        v: &SeatView<'_>,
        p: Option<&Pending<'_>>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<usize, EvalError> {
        self.info.check_call(want, s, out)?;
        let mut w = Work::new(s, &self.l.cfg, self.l.obj_in.k);
        let mut game = [0u8; GAME3_DIM];
        let facts = v
            .facts()
            .or_else(|| p.and_then(|p| p.facts))
            .or(self.facts.as_deref())
            .filter(|_| self.reads_facts());
        let enc = {
            let mut out_v3 = OutV3 {
                game: &mut game,
                seats: w.seats_u7,
                objects: w.s1.objs_u7,
                groups: w.groups,
                options: w.opts_u7,
                opt_refs: w.opt_refs,
                opt_seats: w.opt_seats,
            };
            encode_view_v3_with(v, p, facts, &mut out_v3).map_err(|_| EvalError::Obs)?
        };
        if self.uses_cardlib() {
            expand_objs_cardlib_view(v, enc.objects, facts, w.s1.objs_u7);
        }
        self.forward(&game, enc, want, &mut w, out)?;
        Ok(enc.options)
    }
}

impl Model for Attn {
    fn info(&self) -> &ModelInfo {
        &self.info
    }

    fn eval(
        &self,
        x: &Obs<'_>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        self.info.check_call(want, s, out)?;
        x.check(&ROWS_2).map_err(|_| EvalError::Obs)?;
        let mut w = Work::new(s, &self.l.cfg, self.l.obj_in.k);
        let mut game = [0u8; GAME3_DIM];
        let facts = self.facts.as_deref().filter(|_| self.reads_facts());
        let enc = {
            let mut out_v3 = OutV3 {
                game: &mut game,
                seats: w.seats_u7,
                objects: w.s1.objs_u7,
                groups: w.groups,
                options: w.opts_u7,
                opt_refs: w.opt_refs,
                opt_seats: w.opt_seats,
            };
            encode_obs_v3(x.cells, x.rows, x.options, x.n, facts, &mut out_v3)
                .map_err(|_| EvalError::Obs)?
        };
        if self.uses_cardlib() {
            expand_objs_cardlib_obs(x.cells, enc.objects, facts, w.s1.objs_u7);
        }
        self.forward(&game, enc, want, &mut w, out)
    }

    fn eval_view(
        &self,
        v: &SeatView<'_>,
        p: Option<&Pending<'_>>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Option<Result<usize, EvalError>> {
        Some(self.eval_view_impl(v, p, want, s, out))
    }
}
