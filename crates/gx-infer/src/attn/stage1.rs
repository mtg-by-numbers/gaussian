//! Stage 1 object projections (`obj_in`, `k_proj`, `v_proj`) and bit-exact
//! direct-mapped entity cache miss-batching for `attn/1`.

use gx_encode::rows::ROWS_2;
use gx_encode::rows::v3::OBJ3_DIM;
use gx_simd::{Level, ShapeError};

use crate::attn::model::Layers;
use crate::attn::requant_i8;
use crate::model::{EvalError, OBJ_CACHE_DIM, OBJ_CACHE_SCORES, ObjCache};

pub(super) const MAX_OBJS: usize = ROWS_2.blocks[2].rows.max();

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
    /// Total scratch byte count reserved for Stage 1 buffers at model width `d`.
    pub(super) const fn scratch_bytes(d: usize) -> usize {
        MAX_OBJS * OBJ3_DIM // objs_u7
            + MAX_OBJS * d // obj_emb
            + MAX_OBJS * d // k_obj (i8 as u8)
            + MAX_OBJS * d // v_obj
            + MAX_OBJS * OBJ3_DIM // miss_rows
            + MAX_OBJS * d // miss_emb
            + MAX_OBJS * d // miss_k
            + MAX_OBJS * d // miss_v
    }

    /// Carves Stage 1 byte slices from `bytes` and binds `obj_cache`.
    pub(super) fn take(
        bytes: &mut &'s mut [u8],
        obj_cache: Option<&'s mut ObjCache>,
        d: usize,
    ) -> Stage1Bufs<'s> {
        Stage1Bufs {
            objs_u7: take(bytes, MAX_OBJS * OBJ3_DIM),
            obj_emb: take(bytes, MAX_OBJS * d),
            k_obj: take(bytes, MAX_OBJS * d),
            v_obj: take(bytes, MAX_OBJS * d),
            miss_rows: take(bytes, MAX_OBJS * OBJ3_DIM),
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
        let Some(cache) = self
            .obj_cache
            .as_deref_mut()
            .filter(|_| d == OBJ_CACHE_DIM && kh <= OBJ_CACHE_SCORES)
        else {
            project_objects(
                level,
                l,
                &self.objs_u7[..n_obj * OBJ3_DIM],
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

        let (mut miss_idx, mut miss_slot, mut miss_tag) =
            ([0u16; MAX_OBJS], [0u16; MAX_OBJS], [0u64; MAX_OBJS]);
        let mut n_miss = 0usize;
        for i in 0..n_obj {
            let row = &self.objs_u7[i * OBJ3_DIM..(i + 1) * OBJ3_DIM];
            let dst = i * OBJ_CACHE_DIM..(i + 1) * OBJ_CACHE_DIM;
            let dst_emb = want_emb.then(|| &mut self.obj_emb[dst.clone()]);
            match cache.probe(row, dst_emb, &mut self.v_obj[dst]) {
                Ok(sc) => {
                    for (hk, &s) in sc[..kh].iter().enumerate() {
                        scores_hk[hk * n_obj + i] = s;
                    }
                }
                Err((slot, tag)) => {
                    self.miss_rows[n_miss * OBJ3_DIM..(n_miss + 1) * OBJ3_DIM].copy_from_slice(row);
                    miss_idx[n_miss] = i as u16;
                    miss_slot[n_miss] = slot;
                    miss_tag[n_miss] = tag;
                    n_miss += 1;
                }
            }
        }
        if n_miss == 0 {
            return Ok(true);
        }

        let miss_len = n_miss * OBJ_CACHE_DIM;
        project_objects(
            level,
            l,
            &self.miss_rows[..n_miss * OBJ3_DIM],
            n_miss,
            &mut acc[..miss_len],
            (
                &mut self.miss_emb[..miss_len],
                &mut self.miss_k[..miss_len],
                &mut self.miss_v[..miss_len],
            ),
        )?;
        for m in 0..n_miss {
            let i = usize::from(miss_idx[m]);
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
                self.obj_emb[dst.clone()].copy_from_slice(emb);
            }
            self.v_obj[dst].copy_from_slice(v);
            cache.store(
                miss_slot[m],
                miss_tag[m],
                &self.miss_rows[m * OBJ3_DIM..(m + 1) * OBJ3_DIM],
                emb,
                &sc,
                v,
            );
        }
        Ok(true)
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
