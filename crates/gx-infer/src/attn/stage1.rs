//! Stage 1 object projections (`obj_in`, `k_proj`, `v_proj`) and bit-exact
//! direct-mapped entity cache miss-batching for `attn/1`.

use gx_encode::rows::ROWS_2;
use gx_simd::{Level, ShapeError};

use crate::attn::model::Layers;
use crate::attn::requant_i8;
use crate::model::{EvalError, OBJ_CACHE_DIM, OBJ_CACHE_SCORES, ObjCache};

pub(crate) const MAX_OBJS: usize = ROWS_2.blocks[2].rows.max();

const SCORE_TILE: usize = 8;

/// Flushes `len` contiguous hit rows starting at `run_start` from `tile` into
/// `scores_hk` (`[kh][n_obj]`), turning `len * kh` strided 4-byte stores into
/// contiguous `len`-element stores per `(h, k)` row.
#[inline]
fn flush_scores_tile(
    tile: &[[i32; OBJ_CACHE_SCORES]; SCORE_TILE],
    run_start: usize,
    len: usize,
    kh: usize,
    n_obj: usize,
    scores_hk: &mut [i32],
) {
    for hk in 0..kh {
        let dst = &mut scores_hk[hk * n_obj + run_start..hk * n_obj + run_start + len];
        for (dst_el, row) in dst.iter_mut().zip(&tile[..len]) {
            *dst_el = row[hk];
        }
    }
}

/// Copies a 32-byte `v` row into `v_obj` either head-major (`[4][n_obj][8]`)
/// when `head_major` is true, or row-major (`[n_obj][32]`) otherwise.
#[inline]
fn store_v_row(v_obj: &mut [u8], v: &[u8], i: usize, n_obj: usize, head_major: bool) {
    if head_major {
        let head_stride = n_obj * 8;
        let base = i * 8;
        for h in 0..4 {
            v_obj[h * head_stride + base..h * head_stride + base + 8]
                .copy_from_slice(&v[h * 8..h * 8 + 8]);
        }
    } else {
        v_obj[i * OBJ_CACHE_DIM..(i + 1) * OBJ_CACHE_DIM].copy_from_slice(v);
    }
}

#[inline]
fn take<'a>(rest: &mut &'a mut [u8], n: usize) -> &'a mut [u8] {
    let (a, b) = core::mem::take(rest).split_at_mut(n);
    *rest = b;
    a
}

#[inline]
fn k_err<T>(r: Result<T, ShapeError>) -> Result<T, EvalError> {
    r.map_err(|_| EvalError::Obs)
}

/// Scratch slices and optional entity cache backing Stage 1 object encoding.
pub(super) struct Stage1Bufs<'s> {
    pub(super) objs_u7: &'s mut [u8],
    pub(super) obj_emb: &'s mut [u8],
    pub(super) k_obj: &'s mut [u8],
    pub(super) v_obj: &'s mut [u8],
    miss_rows: &'s mut [u8],
    miss_emb: &'s mut [u8],
    miss_k: &'s mut [u8],
    miss_v: &'s mut [u8],
    obj_cache: Option<&'s mut ObjCache>,
}

impl<'s> Stage1Bufs<'s> {
    /// Total scratch byte count reserved for Stage 1 buffers at model width `d`
    /// and object row width `obj_w` (`72` for `rows/3`, `136` for `FRONT_CARDLIB`).
    pub(super) const fn scratch_bytes(d: usize, obj_w: usize) -> usize {
        MAX_OBJS * obj_w // objs_u7
            + MAX_OBJS * d // obj_emb
            + MAX_OBJS * d // k_obj (i8 as u8)
            + MAX_OBJS * d // v_obj
            + MAX_OBJS * obj_w // miss_rows
            + MAX_OBJS * d // miss_emb
            + MAX_OBJS * d // miss_k
            + MAX_OBJS * d // miss_v
    }

    /// Carves Stage 1 byte slices from `bytes` and binds `obj_cache`.
    pub(super) fn take(
        bytes: &mut &'s mut [u8],
        obj_cache: Option<&'s mut ObjCache>,
        d: usize,
        obj_w: usize,
    ) -> Stage1Bufs<'s> {
        Stage1Bufs {
            objs_u7: take(bytes, MAX_OBJS * obj_w),
            obj_emb: take(bytes, MAX_OBJS * d),
            k_obj: take(bytes, MAX_OBJS * d),
            v_obj: take(bytes, MAX_OBJS * d),
            miss_rows: take(bytes, MAX_OBJS * obj_w),
            miss_emb: take(bytes, MAX_OBJS * d),
            miss_k: take(bytes, MAX_OBJS * d),
            miss_v: take(bytes, MAX_OBJS * d),
            obj_cache,
        }
    }

    /// Runs Stage 1 object projections (`obj_in`, `k_proj`, `v_proj`), accelerated
    /// by the bit-exact direct-mapped entity cache when `d_model == 32` and
    /// `k_latents * n_heads <= OBJ_CACHE_SCORES`.
    ///
    /// Returns `Ok(true)` when the cache path populated `scores_hk` (transposed
    /// as `(h * k + ki) * n_obj + i`) directly, or `Ok(false)` when the fallback
    /// path populated `k_obj` instead.
    pub(super) fn encode(
        &mut self,
        level: Level,
        digest: u64,
        l: &Layers,
        (n_obj, want_emb): (usize, bool),
        (acc, scores_hk): (&mut [i32], &mut [i32]),
    ) -> Result<bool, EvalError> {
        let c = l.cfg;
        let d = c.d_model;
        let kh = c.k_latents * c.n_heads;
        let obj_len = n_obj * d;
        let cached = d == OBJ_CACHE_DIM && kh <= OBJ_CACHE_SCORES;
        let row_w = l.obj_in.k;
        let Some(cache) = cached.then(|| self.obj_cache.take()).flatten() else {
            project_objects(
                level,
                l,
                &self.objs_u7[..n_obj * row_w],
                n_obj,
                &mut acc[..obj_len],
                (
                    &mut self.obj_emb[..obj_len],
                    &mut self.k_obj[..obj_len],
                    &mut self.v_obj[..obj_len],
                ),
            )?;
            return Ok(false);
        };
        cache.ensure_digest(digest);
        let n_miss = self.probe_rows(cache, l, (n_obj, want_emb), scores_hk);
        let r = if n_miss > 0 {
            self.fill_misses(cache, level, l, (n_obj, n_miss, want_emb), (acc, scores_hk))
        } else {
            Ok(())
        };
        self.obj_cache = Some(cache);
        r.map(|()| true)
    }

    /// Probes every object row in `cache`, writing hits (v rows, scores) and
    /// gathering miss rows; returns the miss count.
    fn probe_rows(
        &mut self,
        cache: &mut ObjCache,
        l: &Layers,
        (n_obj, want_emb): (usize, bool),
        scores_hk: &mut [i32],
    ) -> usize {
        let row_w = l.obj_in.k;
        let kh = l.cfg.k_latents * l.cfg.n_heads;
        let head_major = l.cfg.n_heads == 4;
        let mut tile = [[0i32; OBJ_CACHE_SCORES]; SCORE_TILE];
        let mut run_start = 0usize;
        let mut run_len = 0usize;
        let mut n_miss = 0usize;
        for i in 0..n_obj {
            let row = &self.objs_u7[i * row_w..(i + 1) * row_w];
            let dst_emb =
                want_emb.then(|| &mut self.obj_emb[i * OBJ_CACHE_DIM..(i + 1) * OBJ_CACHE_DIM]);
            match cache.probe(row, dst_emb) {
                Ok((sc, v)) => {
                    store_v_row(self.v_obj, v, i, n_obj, head_major);
                    tile[run_len] = *sc;
                    run_len += 1;
                    if run_len == SCORE_TILE {
                        flush_scores_tile(&tile, run_start, SCORE_TILE, kh, n_obj, scores_hk);
                        run_start = i + 1;
                        run_len = 0;
                    }
                }
                Err((slot, tag)) => {
                    if run_len > 0 {
                        flush_scores_tile(&tile, run_start, run_len, kh, n_obj, scores_hk);
                        run_len = 0;
                    }
                    run_start = i + 1;
                    self.miss_rows[n_miss * row_w..(n_miss + 1) * row_w].copy_from_slice(row);
                    cache.miss_idx[n_miss] = i as u16;
                    cache.miss_slot[n_miss] = slot;
                    cache.miss_tag[n_miss] = tag;
                    n_miss += 1;
                }
            }
        }
        if run_len > 0 {
            flush_scores_tile(&tile, run_start, run_len, kh, n_obj, scores_hk);
        }
        n_miss
    }

    /// Projects the gathered miss rows and scatters them into the output
    /// buffers and `cache`.
    fn fill_misses(
        &mut self,
        cache: &mut ObjCache,
        level: Level,
        l: &Layers,
        (n_obj, n_miss, want_emb): (usize, usize, bool),
        (acc, scores_hk): (&mut [i32], &mut [i32]),
    ) -> Result<(), EvalError> {
        let row_w = l.obj_in.k;
        let kh = l.cfg.k_latents * l.cfg.n_heads;
        let head_major = l.cfg.n_heads == 4;
        let miss_len = n_miss * OBJ_CACHE_DIM;
        project_objects(
            level,
            l,
            &self.miss_rows[..n_miss * row_w],
            n_miss,
            &mut acc[..miss_len],
            (
                &mut self.miss_emb[..miss_len],
                &mut self.miss_k[..miss_len],
                &mut self.miss_v[..miss_len],
            ),
        )?;
        for m in 0..n_miss {
            let i = usize::from(cache.miss_idx[m]);
            let slot = cache.miss_slot[m];
            let tag = cache.miss_tag[m];
            let src = m * OBJ_CACHE_DIM..(m + 1) * OBJ_CACHE_DIM;
            let dst = i * OBJ_CACHE_DIM..(i + 1) * OBJ_CACHE_DIM;
            let (emb, k_row, v) = (
                &self.miss_emb[src.clone()],
                &self.miss_k[src.clone()],
                &self.miss_v[src],
            );
            let sc = compute_qk_scores(l, k_row);
            for (hk, &s) in sc[..kh].iter().enumerate() {
                scores_hk[hk * n_obj + i] = s;
            }
            if want_emb {
                self.obj_emb[dst].copy_from_slice(emb);
            }
            store_v_row(self.v_obj, v, i, n_obj, head_major);
            cache.store(
                slot,
                tag,
                &self.miss_rows[m * row_w..(m + 1) * row_w],
                emb,
                &sc,
                v,
            );
        }
        Ok(())
    }
}

/// Computes all `n_heads * k_latents` `Q · K^T` attention scores for one
/// projected object key row `k_row` (`d_model` signed `i8` bytes stored as `u8`).
#[inline]
fn compute_qk_scores(l: &Layers, k_row: &[u8]) -> [i32; OBJ_CACHE_SCORES] {
    let c = l.cfg;
    let (k, d, heads, d_head) = (c.k_latents, c.d_model, c.n_heads, c.d_head());
    let mut sc = [0i32; OBJ_CACHE_SCORES];
    for h in 0..heads {
        let off = h * d_head;
        let k_slice = &k_row[off..off + d_head];
        for ki in 0..k {
            let q_slice = &l.latents[ki * d + off..ki * d + off + d_head];
            let mut dot: i32 = 0;
            for j in 0..d_head {
                dot += i32::from(q_slice[j]) * i32::from(k_slice[j] as i8);
            }
            sc[h * k + ki] = dot;
        }
    }
    sc
}

/// Runs `obj_in`, `k_proj` (+ signed requant), and `v_proj` over `n` rows.
fn project_objects(
    level: Level,
    l: &Layers,
    rows: &[u8],
    n: usize,
    acc: &mut [i32],
    (emb, k, v): (&mut [u8], &mut [u8], &mut [u8]),
) -> Result<(), EvalError> {
    k_err(l.obj_in.act(level, rows, n, acc, emb))?;
    k_err(l.k_proj.acc(level, emb, n, acc))?;
    requant_i8(acc, l.k_proj.mult, l.k_proj.shift, k);
    k_err(l.v_proj.act(level, emb, n, acc, v))
}

/// Fixed-width `d_head == 8` weighted sum over row-major `v_obj` into an
/// 8-element `u7` slice, keeping the 8 `i32` accumulators in registers.
#[inline]
pub(super) fn weighted_sum_8(weights: &[i32], v_obj: &[u8], d: usize, off: usize, dst: &mut [u8]) {
    let mut acc = [0i32; 8];
    let mut base = off;
    for &wn in weights {
        if wn != 0 {
            let v: &[u8; 8] = v_obj[base..base + 8].try_into().unwrap();
            for j in 0..8 {
                acc[j] += wn * i32::from(v[j]);
            }
        }
        base += d;
    }
    for (o, &s) in dst.iter_mut().zip(acc.iter()) {
        *o = ((s + 32_768) >> 16).clamp(0, 127) as u8;
    }
}

/// Fixed-width `d_head == 8` weighted sum over head-major packed `v_head`
/// (`[n_obj][8]`) into an 8-element `u7` slice: sequential 8-byte reads with
/// 8 `i32` register accumulators, bit-exact with [`weighted_sum_8`].
#[inline]
pub(super) fn weighted_sum_8_packed(weights: &[i32], v_head: &[u8], dst: &mut [u8]) {
    let mut acc = [0i32; 8];
    let (chunks, _) = v_head.as_chunks::<8>();
    for (&wn, v) in weights.iter().zip(chunks) {
        if wn != 0 {
            for j in 0..8 {
                acc[j] += wn * i32::from(v[j]);
            }
        }
    }
    for (o, &s) in dst.iter_mut().zip(acc.iter()) {
        *o = ((s + 32_768) >> 16).clamp(0, 127) as u8;
    }
}
