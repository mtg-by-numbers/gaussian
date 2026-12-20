//! A caller's working memory for one model call ([`Scratch`]).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md) ("Scratch");
//! the module map row of `gx-infer` in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::mlp3::cache::Mlp3ObjCache;
use crate::model::{ModelInfo, ObjCache};
use gx_encode::rows::v3::{NO_OBJ, NO_SEAT};
use gx_encode::rows::{MAX_TARGETS, ROWS_2};

/// Relation edge, `rows/4` option-key, and object-cache scratch buffers for `mlp/3`.
#[derive(Clone, Debug)]
pub(crate) struct EdgeScratch {
    pub obj_attached: Box<[u16]>,
    pub obj_blocking: Box<[u16]>,
    pub obj_attack_seat: Box<[u8]>,
    pub targets: Box<[(u16, u16)]>,
    pub target_seats: Box<[(u16, u8)]>,
    pub edge_deg: Box<[u16]>,
    pub opt_keys: Box<[(i32, [u8; 4])]>,
    pub cache: Mlp3ObjCache,
}

impl EdgeScratch {
    fn new(wide_cache: bool) -> Self {
        let (no, nt, nop) = (
            ROWS_2.blocks[2].rows.max(),
            usize::from(MAX_TARGETS),
            ROWS_2.options.rows.max(),
        );
        Self {
            obj_attached: vec![NO_OBJ; no].into(),
            obj_blocking: vec![NO_OBJ; no].into(),
            obj_attack_seat: vec![NO_SEAT; no].into(),
            targets: vec![(NO_OBJ, NO_OBJ); nt].into(),
            target_seats: vec![(NO_OBJ, NO_SEAT); nt].into(),
            edge_deg: vec![0; no].into(),
            opt_keys: vec![(0, [0; 4]); nop].into(),
            cache: Mlp3ObjCache::new(wide_cache),
        }
    }
    pub(crate) fn as_v3(&mut self) -> gx_encode::rows::v3::EdgesV3<'_> {
        gx_encode::rows::v3::EdgesV3 {
            obj_attached: &mut self.obj_attached,
            obj_blocking: &mut self.obj_blocking,
            obj_attack_seat: &mut self.obj_attack_seat,
            targets: &mut self.targets,
            target_seats: &mut self.target_seats,
        }
    }
    pub(crate) fn as_v3_with_opt_keys(
        &mut self,
    ) -> (gx_encode::rows::v3::EdgesV3<'_>, &mut [(i32, [u8; 4])]) {
        let e = gx_encode::rows::v3::EdgesV3 {
            obj_attached: &mut self.obj_attached,
            obj_blocking: &mut self.obj_blocking,
            obj_attack_seat: &mut self.obj_attack_seat,
            targets: &mut self.targets,
            target_seats: &mut self.target_seats,
        };
        (e, &mut self.opt_keys)
    }
}

pub(crate) type EdgeParts<'a> = (
    &'a mut [i32],
    &'a mut [u8],
    &'a mut [[u16; 3]],
    &'a mut [[u8; 2]],
    Option<&'a mut EdgeScratch>,
);

fn is_mlp3(info: &ModelInfo) -> bool {
    info.arch == crate::mlp3::NAME && info.major == crate::mlp3::MAJOR
}

/// Caller-owned working memory, sized once from [`ModelInfo::scratch`] and
/// [`ModelInfo::scratch_bytes`]: that many `i32` cells and bytes (a net's `u8`
/// activations), plus an optional Stage 1 entity embedding cache for `attn/1`.
#[derive(Clone, Debug, Default)]
pub struct Scratch {
    cells: Vec<i32>,
    bytes: Vec<u8>,
    obj_cache: Option<Box<ObjCache>>,
    edges: Option<Box<EdgeScratch>>,
    opt_refs: Vec<[u16; 3]>,
    opt_seats: Vec<[u8; 2]>,
}

impl Scratch {
    /// Scratch for `info`'s model.
    pub fn new(info: &ModelInfo) -> Scratch {
        let (is_attn, mlp3) = (info.arch == crate::attn::NAME, is_mlp3(info));
        let obj_cache = is_attn.then(|| Box::new(ObjCache::new()));
        let max_opts = if is_attn || mlp3 {
            ROWS_2.options.rows.max()
        } else {
            0
        };
        Scratch {
            cells: vec![0; info.scratch as usize],
            bytes: vec![0; info.scratch_bytes as usize],
            obj_cache,
            edges: mlp3.then(|| Box::new(EdgeScratch::new(info.needs_cardlib()))),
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
        let (is_attn, mlp3) = (info.arch == crate::attn::NAME, is_mlp3(info));
        if is_attn && self.obj_cache.is_none() {
            self.obj_cache = Some(Box::new(ObjCache::new()));
        }
        if mlp3 {
            match self.edges.as_deref_mut() {
                None => self.edges = Some(Box::new(EdgeScratch::new(info.needs_cardlib()))),
                Some(e) if info.needs_cardlib() => e.cache.ensure_wide(),
                Some(_) => {}
            }
        }
        if is_attn || mlp3 {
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
        let (is_attn, mlp3) = (info.arch == crate::attn::NAME, is_mlp3(info));
        self.cells.len() >= n
            && self.bytes.len() >= info.scratch_bytes as usize
            && (!is_attn || self.obj_cache.is_some())
            && (!mlp3
                || self
                    .edges
                    .as_ref()
                    .is_some_and(|e| !info.needs_cardlib() || e.cache.is_wide()))
            && (!(is_attn || mlp3) || self.opt_refs.len() >= ROWS_2.options.rows.max())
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

    pub(crate) fn parts_with_edges(&mut self) -> EdgeParts<'_> {
        let e = self.edges.as_deref_mut();
        (
            &mut self.cells,
            &mut self.bytes,
            &mut self.opt_refs,
            &mut self.opt_seats,
            e,
        )
    }

    /// Cumulative `(hits, misses)` of the Stage 1 entity cache (`(0, 0)` if unused).
    pub fn cache_stats(&self) -> (u64, u64) {
        let (h0, m0) = self
            .obj_cache
            .as_deref()
            .map_or((0, 0), |c| (c.hits, c.misses));
        let (h1, m1) = self
            .edges
            .as_deref()
            .map_or((0, 0), |e| (e.cache.hits, e.cache.misses));
        (h0 + h1, m0 + m1)
    }

    /// Resets the Stage 1 entity cache hit/miss counters without clearing cached entries.
    pub fn reset_cache_stats(&mut self) {
        if let Some(c) = self.obj_cache.as_deref_mut() {
            c.hits = 0;
            c.misses = 0;
        }
        if let Some(e) = self.edges.as_deref_mut() {
            e.cache.hits = 0;
            e.cache.misses = 0;
        }
    }

    /// Clears all entries and counters in the Stage 1 entity cache.
    pub fn clear_cache(&mut self) {
        if let Some(c) = self.obj_cache.as_deref_mut() {
            c.clear(None);
            c.hits = 0;
            c.misses = 0;
        }
        if let Some(e) = self.edges.as_deref_mut() {
            e.cache.clear(None);
            e.cache.hits = 0;
            e.cache.misses = 0;
        }
    }
}
