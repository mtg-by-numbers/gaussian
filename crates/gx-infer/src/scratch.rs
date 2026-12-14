//! A caller's working memory for one model call ([`Scratch`]).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md) ("Scratch");
//! the module map row of `gx-infer` in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::model::{ModelInfo, ObjCache};

/// Caller-owned working memory, sized once from [`ModelInfo::scratch`] and
/// [`ModelInfo::scratch_bytes`]: that many `i32` cells and bytes (a net's `u8`
/// activations), plus an optional Stage 1 entity embedding cache for `attn/1`.
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    cells: Vec<i32>,
    bytes: Vec<u8>,
    obj_cache: Option<Box<ObjCache>>,
    opt_refs: Vec<[u16; 3]>,
    opt_seats: Vec<[u8; 2]>,
}

impl Scratch {
    /// Scratch for `info`'s model.
    pub fn new(info: &ModelInfo) -> Scratch {
        let is_attn = info.arch == crate::attn::NAME;
        let obj_cache = is_attn.then(|| Box::new(ObjCache::new()));
        let max_opts = if is_attn {
            gx_encode::rows::ROWS_2.options.rows.max()
        } else {
            0
        };
        Scratch {
            cells: vec![0; info.scratch as usize],
            bytes: vec![0; info.scratch_bytes as usize],
            obj_cache,
            opt_refs: vec![[gx_encode::rows::v3::NO_OBJ; 3]; max_opts],
            opt_seats: vec![[gx_encode::rows::v3::NO_SEAT; 2]; max_opts],
        }
    }

    /// Grows it (never shrinks) to what `info`'s model needs, so one scratch
    /// serves several models in turn: the entity cache is checked by the
    /// model's digest at every use, and nothing else carries across a call.
    pub fn fit(&mut self, info: &ModelInfo) {
        let n = info.scratch as usize;
        if self.cells.len() < n {
            self.cells = vec![0; n];
        }
        if self.bytes.len() < info.scratch_bytes as usize {
            self.bytes = vec![0; info.scratch_bytes as usize];
        }
        if info.arch == crate::attn::NAME {
            if self.obj_cache.is_none() {
                self.obj_cache = Some(Box::new(ObjCache::new()));
            }
            let m = gx_encode::rows::ROWS_2.options.rows.max();
            if self.opt_refs.len() < m {
                self.opt_refs = vec![[gx_encode::rows::v3::NO_OBJ; 3]; m];
                self.opt_seats = vec![[gx_encode::rows::v3::NO_SEAT; 2]; m];
            }
        }
    }

    /// Whether [`Scratch::fit`] to `info` would allocate nothing.
    pub fn fits(&self, info: &ModelInfo) -> bool {
        let n = info.scratch as usize;
        self.cells.len() >= n
            && self.bytes.len() >= info.scratch_bytes as usize
            && (info.arch != crate::attn::NAME || self.obj_cache.is_some())
    }

    /// Its cells.
    pub fn cells(&mut self) -> &mut [i32] {
        &mut self.cells
    }

    /// Its cells and its bytes.
    pub fn parts(&mut self) -> (&mut [i32], &mut [u8]) {
        (&mut self.cells, &mut self.bytes)
    }

    /// Its cells, bytes, optional Stage 1 entity cache, and option ref/seat scratch.
    #[allow(clippy::type_complexity)]
    pub(crate) fn parts_with_cache(
        &mut self,
    ) -> (
        &mut [i32],
        &mut [u8],
        Option<&mut ObjCache>,
        &mut [[u16; 3]],
        &mut [[u8; 2]],
    ) {
        (
            &mut self.cells,
            &mut self.bytes,
            self.obj_cache.as_deref_mut(),
            &mut self.opt_refs,
            &mut self.opt_seats,
        )
    }

    /// Cumulative `(hits, misses)` of the Stage 1 entity cache (`(0, 0)` if unused).
    pub fn cache_stats(&self) -> (u64, u64) {
        self.obj_cache
            .as_deref()
            .map_or((0, 0), |c| (c.hits, c.misses))
    }

    /// Resets the Stage 1 entity cache hit/miss counters without clearing cached entries.
    pub fn reset_cache_stats(&mut self) {
        if let Some(c) = self.obj_cache.as_deref_mut() {
            c.hits = 0;
            c.misses = 0;
        }
    }

    /// Clears all entries and counters in the Stage 1 entity cache.
    pub fn clear_cache(&mut self) {
        if let Some(c) = self.obj_cache.as_deref_mut() {
            c.clear(None);
            c.hits = 0;
            c.misses = 0;
        }
    }
}
