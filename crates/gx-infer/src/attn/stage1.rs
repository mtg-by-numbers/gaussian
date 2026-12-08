//! Stage 1 object projections (`obj_in`, `k_proj`, `v_proj`) and bit-exact
//! direct-mapped entity cache miss-batching for `attn/1`.

use gx_encode::rows::ROWS_2;
use gx_encode::rows::v3::OBJ3_DIM;
use gx_simd::{Level, ShapeError};

use crate::attn::model::Layers;
use crate::attn::requant_i8;
use crate::model::{EvalError, OBJ_CACHE_DIM, ObjCache};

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
    /// by the bit-exact direct-mapped entity cache when `d_model == 32`.
    pub(super) fn encode(
        &mut self,
        level: Level,
        digest: u64,
        l: &Layers,
        n_obj: usize,
        acc: &mut [i32],
    ) -> Result<(), EvalError> {
        let d = l.cfg.d_model;
        let obj_len = n_obj * d;
        let Some(cache) = self.obj_cache.as_deref_mut().filter(|_| d == OBJ_CACHE_DIM) else {
            return project_objects(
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
            );
        };
        cache.ensure_digest(digest);

        let (mut miss_idx, mut miss_slot, mut miss_tag) =
            ([0u16; MAX_OBJS], [0u16; MAX_OBJS], [0u64; MAX_OBJS]);
        let mut n_miss = 0usize;
        for i in 0..n_obj {
            let row = &self.objs_u7[i * OBJ3_DIM..(i + 1) * OBJ3_DIM];
            let dst = i * OBJ_CACHE_DIM..(i + 1) * OBJ_CACHE_DIM;
            if let Some((slot, tag)) = cache.probe(
                row,
                &mut self.obj_emb[dst.clone()],
                &mut self.k_obj[dst.clone()],
                &mut self.v_obj[dst],
            ) {
                self.miss_rows[n_miss * OBJ3_DIM..(n_miss + 1) * OBJ3_DIM].copy_from_slice(row);
                miss_idx[n_miss] = i as u16;
                miss_slot[n_miss] = slot;
                miss_tag[n_miss] = tag;
                n_miss += 1;
            }
        }
        if n_miss == 0 {
            return Ok(());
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
            let (emb, k, v) = (
                &self.miss_emb[src.clone()],
                &self.miss_k[src.clone()],
                &self.miss_v[src],
            );
            self.obj_emb[dst.clone()].copy_from_slice(emb);
            self.k_obj[dst.clone()].copy_from_slice(k);
            self.v_obj[dst].copy_from_slice(v);
            cache.store(
                miss_slot[m],
                miss_tag[m],
                &self.miss_rows[m * OBJ3_DIM..(m + 1) * OBJ3_DIM],
                emb,
                k,
                v,
            );
        }
        Ok(())
    }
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
