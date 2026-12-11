//! `gx-infer::model`: the `Model` trait a net implements, what it reads and
//! writes, and [`Uniform`], the model with no weights.
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract)
//! ("The contract", "The rules a model keeps inside a search"); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A [`Model`] reads one seat's encoder output ([`Obs`]) and writes the heads
//! the caller asks for ([`Heads`]) into the caller's [`Out`], one slice per
//! head of its manifest ([`ModelInfo::heads`]). It is `&self` with the
//! caller's [`Scratch`], so one loaded net is shared read-only by every seat
//! and thread. The search's composition of signals is
//! `gx_search::eval::Evaluator`; a model is one signal of it.
//!
//! The contract: `eval` neither allocates, reads a clock nor panics; a
//! refusal is a typed [`EvalError`]. Row `i` of [`Model::eval_batch`] equals
//! [`Model::eval`] of observation `i` alone, bit for bit, in any order. Cells
//! past a block's row count and option rows past `n` are never read. Cell
//! `r` of a per-seat head belongs to the seat in row `r` of the `seats`
//! block (`rows/1`: relative seat `r`, the viewer first, then turn order),
//! so the cells turn with the seat rows; a [`Norm::Shares`] head sums to
//! [`POT`] over its cells. An exact model ([`ModelInfo::exact`]) gives the
//! same bits on every machine. `gx_infer::kit::check` proves all of it.

use gx_encode::rows::v3::OBJ3_DIM;
use gx_encode::view::Pending;
use gx_encode::{Rows, Schema, SeatView};

/// The pot a value head shares out: the search leaf's unit
/// (`gx_search::sim::leaf::POT`).
pub const POT: i32 = 65_536;

/// A [`Unit::Logit`] cell's steps a doubling, `2^16`: its logits are Q16,
/// base 2, so a prior is `fixed::softmax_q16` of them at this shift (the
/// trainer rounds its policy layer to it, `gx_train::quant::POLICY_SHIFT`).
pub const LOGIT_SHIFT: u8 = 16;

/// The most heads a manifest holds ([`Heads`] is a bit set of them).
pub const MAX_HEADS: usize = 32;

/// What a head's cells are indexed by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One cell per relative seat.
    Seat = 1,
    /// One cell per option row of the observation (`len` is the most).
    Option = 2,
    /// A fixed number of cells (`threat`'s 4 by 4, say).
    Fixed = 3,
}

/// What a head's cells measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Shares of [`POT`].
    Pot = 1,
    /// Fixed-point logits, Q16 ([`LOGIT_SHIFT`] steps a doubling).
    Logit = 2,
    /// A count (turns, cards), Q16.
    Count = 3,
}

/// What turns a head's raw cells into its unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Norm {
    /// The cells are the unit already.
    None = 0,
    /// Largest-remainder apportionment of [`POT`].
    Shares = 1,
}

/// One head of a model's manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadSpec {
    /// Its name (`value`, `policy`, ...): what a seat lists.
    pub name: String,
    /// What its cells are indexed by.
    pub shape: Shape,
    /// Its cells: the seat count, the most options, or the fixed size.
    pub len: u16,
    /// What its cells measure.
    pub unit: Unit,
    /// How its cells were normalised.
    pub norm: Norm,
}

/// What a model is: read from its net file's header, or built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    /// The net's name.
    pub name: String,
    /// The architecture's registry name.
    pub arch: String,
    /// The architecture's major version.
    pub major: u16,
    /// The front-end version (the input layer's reading of the rows).
    pub front: u32,
    /// The net file's digest: what a label prints, never a path.
    pub digest: u64,
    /// The encoder it reads, by registry name.
    pub encoder: String,
    /// That encoder's schema hash.
    pub encoder_hash: u64,
    /// The card vocabulary it was trained under (name, hash), if any.
    pub vocab: Option<(String, u64)>,
    /// Its heads, in output order.
    pub heads: Vec<HeadSpec>,
    /// Integer arithmetic only: the same bits on every machine.
    pub exact: bool,
    /// `i32` cells of [`Scratch`] one `eval` needs.
    pub scratch: u32,
    /// The golden digests of the kit's two fixed observations
    /// (`gx_infer::kit::gold`), from the file's optional `GOLD` section.
    pub gold: Option<[u64; 2]>,
}

/// A set of heads, by manifest index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Heads(pub u32);

impl Heads {
    /// No head.
    pub const NONE: Heads = Heads(0);

    /// Head `i` alone.
    pub fn one(i: usize) -> Heads {
        Heads(1u32.checked_shl(i as u32).unwrap_or(0))
    }

    /// Whether head `i` is in the set.
    pub fn has(self, i: usize) -> bool {
        self.0 & Heads::one(i).0 != 0
    }
}

/// Why `eval` wrote nothing usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// `want` names a head past the manifest.
    Head(u8),
    /// The observation is short of the schema, or has more options than
    /// the option block holds.
    Obs,
    /// The output is shorter than [`ModelInfo::out_cells`].
    Out {
        /// Cells needed.
        need: usize,
        /// Cells given.
        have: usize,
    },
    /// The scratch is shorter than [`ModelInfo::scratch`].
    Scratch,
    /// A batch's observations and outputs differ in number.
    Batch,
}

/// One seat's encoder output at one decision.
#[derive(Clone, Copy, Debug)]
pub struct Obs<'a> {
    /// The state cells, every block at its maximum row count.
    pub cells: &'a [i32],
    /// The row count per state block.
    pub rows: &'a [u16],
    /// The option rows, in legal-list order.
    pub options: &'a [i32],
    /// The option count; 0 asks for no option head (a leaf).
    pub n: u16,
}

/// Why an observation does not fit its encoder's schema ([`Obs::check`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObsError {
    /// Row counts given for another number of blocks.
    Blocks {
        /// The schema's blocks.
        need: usize,
        /// Counts given.
        have: usize,
    },
    /// State cells other than every block at its maximum row count.
    Cells {
        /// The schema's cells.
        need: usize,
        /// Cells given.
        have: usize,
    },
    /// Block `block`'s count is past its bound, or not its fixed count.
    Rows {
        /// The block's index.
        block: usize,
        /// The count given.
        rows: u16,
    },
    /// More options than the option block holds.
    Count(u16),
    /// Option cells short of `n` rows, or not whole rows.
    Options {
        /// Cells `n` rows need.
        need: usize,
        /// Cells given.
        have: usize,
    },
}

impl Obs<'_> {
    /// Checks this observation against its encoder's schema: one count per
    /// block within its bound (equal for a fixed block), the state cells
    /// every block at its maximum, `n` within the option bound, and the
    /// option cells whole rows, at least `n` of them.
    pub fn check(&self, s: &Schema) -> Result<(), ObsError> {
        let (need, have) = (s.blocks.len(), self.rows.len());
        if need != have {
            return Err(ObsError::Blocks { need, have });
        }
        let (need, have) = (s.cells(), self.cells.len());
        if need != have {
            return Err(ObsError::Cells { need, have });
        }
        for (block, (b, &rows)) in s.blocks.iter().zip(self.rows).enumerate() {
            let ok = match b.rows {
                Rows::Fixed(k) => rows == k,
                Rows::Max(k) => rows <= k,
            };
            if !ok {
                return Err(ObsError::Rows { block, rows });
            }
        }
        if self.n > most(s.options.rows) {
            return Err(ObsError::Count(self.n));
        }
        let (need, have) = (s.option_cells(usize::from(self.n)), self.options.len());
        let w = s.options.width().max(1);
        if have < need || have % w != 0 {
            return Err(ObsError::Options { need, have });
        }
        Ok(())
    }
}

/// A block's row bound.
pub fn most(r: Rows) -> u16 {
    match r {
        Rows::Fixed(n) | Rows::Max(n) => n,
    }
}

/// Caller-owned output: head `i` at [`ModelInfo::offset`]`(i)`.
pub struct Out<'a> {
    /// At least [`ModelInfo::out_cells`].
    pub cells: &'a mut [i32],
}

/// Direct-mapped entity cache capacity (power of two).
pub(crate) const OBJ_CACHE_CAP: usize = 1024;
/// Object row width cached by [`ObjCache`] (`rows/3` object features).
pub(crate) const OBJ_CACHE_KEY_LEN: usize = OBJ3_DIM;
/// Model width (`d_model`) accelerated by [`ObjCache`].
pub(crate) const OBJ_CACHE_DIM: usize = 32;
/// Maximum `k_latents * n_heads` attention scores cached per object in [`ObjCache`].
pub(crate) const OBJ_CACHE_SCORES: usize = 16;

/// One direct-mapped Stage 1 entity cache entry (`obj_in + Q·K^T + v_proj`).
///
/// Stores the full 72-byte input row (`key`) for 100% collision-free bit-exactness,
/// plus precomputed `Q · K^T` attention scores (a pure function of the row and
/// model weights, invalidated on `digest` change).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct ObjCacheEntry {
    /// `0` means empty; otherwise `hash | 1`.
    pub tag: u64,
    pub key: [u8; OBJ_CACHE_KEY_LEN],
    pub emb: [u8; OBJ_CACHE_DIM],
    pub v: [u8; OBJ_CACHE_DIM],
    pub scores: [i32; OBJ_CACHE_SCORES],
}

impl ObjCacheEntry {
    const EMPTY: ObjCacheEntry = ObjCacheEntry {
        tag: 0,
        key: [0; OBJ_CACHE_KEY_LEN],
        emb: [0; OBJ_CACHE_DIM],
        v: [0; OBJ_CACHE_DIM],
        scores: [0; OBJ_CACHE_SCORES],
    };
}

/// Hit payload returned by [`ObjCache::probe`]: `(scores, v)`.
pub(crate) type CacheHit<'a> = (&'a [i32; OBJ_CACHE_SCORES], &'a [u8; OBJ_CACHE_DIM]);

/// Direct-mapped cache of `attn/1` Stage 1 object projections (`d_model == 32`),
/// plus reusable miss-batching scratch arrays so `Stage1Bufs::encode` does zero
/// stack initialisation on every call.
#[derive(Clone, Debug)]
pub(crate) struct ObjCache {
    pub digest: Option<u64>,
    pub hits: u64,
    pub misses: u64,
    pub entries: Box<[ObjCacheEntry]>,
    pub miss_idx: Box<[u16]>,
    pub miss_slot: Box<[u16]>,
    pub miss_tag: Box<[u64]>,
}

impl ObjCache {
    fn new() -> ObjCache {
        let max_objs = gx_encode::rows::ROWS_2.blocks[2].rows.max();
        ObjCache {
            digest: None,
            hits: 0,
            misses: 0,
            entries: vec![ObjCacheEntry::EMPTY; OBJ_CACHE_CAP].into_boxed_slice(),
            miss_idx: vec![0; max_objs].into_boxed_slice(),
            miss_slot: vec![0; max_objs].into_boxed_slice(),
            miss_tag: vec![0; max_objs].into_boxed_slice(),
        }
    }

    pub(crate) fn ensure_digest(&mut self, digest: u64) {
        if self.digest != Some(digest) {
            self.clear(Some(digest));
        }
    }

    /// Probes the cache for `row`. On hit, copies `emb` when `dst_emb` is
    /// `Some` and returns `Ok((&entry.scores, &entry.v))`; on miss, returns
    /// `Err((slot, tag))`.
    #[inline]
    pub(crate) fn probe(
        &mut self,
        row: &[u8],
        dst_emb: Option<&mut [u8]>,
    ) -> Result<CacheHit<'_>, (u16, u64)> {
        let h = hash_obj_row(row);
        let tag = h | 1;
        let slot = (h as usize) & (OBJ_CACHE_CAP - 1);
        let entry = &self.entries[slot];
        if entry.tag == tag && entry.key == row {
            if let Some(emb) = dst_emb {
                emb.copy_from_slice(&entry.emb);
            }
            self.hits += 1;
            let e = &self.entries[slot];
            Ok((&e.scores, &e.v))
        } else {
            self.misses += 1;
            Err((slot as u16, tag))
        }
    }

    #[inline]
    pub(crate) fn store(
        &mut self,
        slot: u16,
        tag: u64,
        row: &[u8],
        emb: &[u8],
        scores: &[i32; OBJ_CACHE_SCORES],
        v: &[u8],
    ) {
        let entry = &mut self.entries[usize::from(slot)];
        entry.tag = tag;
        entry.key.copy_from_slice(row);
        entry.emb.copy_from_slice(emb);
        entry.v.copy_from_slice(v);
        entry.scores = *scores;
    }

    pub(crate) fn clear(&mut self, digest: Option<u64>) {
        for e in self.entries.iter_mut() {
            e.tag = 0;
        }
        self.digest = digest;
    }
}

/// Deterministic 64-bit hash of a 72-byte `rows/3` object row (3-way parallel
/// accumulation over the 9 `u64` words to shorten the multiply dependency chain).
#[inline]
pub(crate) fn hash_obj_row(row: &[u8]) -> u64 {
    debug_assert_eq!(row.len(), OBJ_CACHE_KEY_LEN);
    let (chunks, _) = row.as_chunks::<8>();
    let mut h0: u64 = 0x517c_c1b7_2722_0a95;
    let mut h1: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut h2: u64 = 0xbf58_476d_1ce4_e5b9;
    for c in &chunks[0..3] {
        h0 = (h0 ^ u64::from_le_bytes(*c)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    for c in &chunks[3..6] {
        h1 = (h1 ^ u64::from_le_bytes(*c)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    }
    for c in &chunks[6..9] {
        h2 = (h2 ^ u64::from_le_bytes(*c)).wrapping_mul(0x94d0_49bb_1331_11eb);
    }
    let mut h = (h0 ^ h1.rotate_left(21) ^ h2.rotate_left(43)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// Caller-owned working memory, sized once from [`ModelInfo::scratch`]:
/// that many `i32` cells and four times as many bytes (a net's `u8`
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
            bytes: vec![0; 4 * info.scratch as usize],
            obj_cache,
            opt_refs: vec![[gx_encode::rows::v3::NO_OBJ; 3]; max_opts],
            opt_seats: vec![[gx_encode::rows::v3::NO_SEAT; 2]; max_opts],
        }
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

impl ModelInfo {
    /// The first output cell of head `i`.
    pub fn offset(&self, i: usize) -> usize {
        self.heads.iter().take(i).map(|h| usize::from(h.len)).sum()
    }

    /// Output cells with every head written.
    pub fn out_cells(&self) -> usize {
        self.offset(self.heads.len())
    }

    /// Every head of the manifest.
    pub fn all(&self) -> Heads {
        Heads(
            1u32.checked_shl(self.heads.len() as u32)
                .map_or(u32::MAX, |b| b - 1),
        )
    }

    /// The index of the head called `name`.
    pub fn head(&self, name: &str) -> Option<usize> {
        self.heads.iter().position(|h| h.name == name)
    }

    /// The heads a seat lists, or the first it lists that this model lacks.
    pub fn want(&self, names: &[&str]) -> Result<Heads, String> {
        names
            .iter()
            .try_fold(Heads::NONE, |w, n| match self.head(n) {
                Some(i) => Ok(Heads(w.0 | Heads::one(i).0)),
                None => Err((*n).to_owned()),
            })
    }

    /// Checks `want`, `out` and `s` against this model: the common front
    /// of every `eval`.
    pub fn check_call(&self, want: Heads, s: &mut Scratch, out: &Out<'_>) -> Result<(), EvalError> {
        let bad = want.0 & !self.all().0;
        if bad != 0 {
            return Err(EvalError::Head(bad.trailing_zeros() as u8));
        }
        let need = self.out_cells();
        if out.cells.len() < need {
            return Err(EvalError::Out {
                need,
                have: out.cells.len(),
            });
        }
        if s.cells().len() < self.scratch as usize {
            return Err(EvalError::Scratch);
        }
        Ok(())
    }
}

/// A net, loaded or built in.
pub trait Model {
    /// What it is.
    fn info(&self) -> &ModelInfo;

    /// Writes the heads in `want` for observation `x` into `out`.
    fn eval(
        &self,
        x: &Obs<'_>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError>;

    /// `eval` of each observation; an override is bit for bit the same.
    fn eval_batch(
        &self,
        xs: &[Obs<'_>],
        want: Heads,
        s: &mut Scratch,
        outs: &mut [Out<'_>],
    ) -> Result<(), EvalError> {
        if xs.len() != outs.len() {
            return Err(EvalError::Batch);
        }
        xs.iter()
            .zip(outs.iter_mut())
            .try_for_each(|(x, o)| self.eval(x, want, s, o))
    }

    /// Optional fused direct evaluation from a [`SeatView`] (and optional
    /// [`Pending`] options), bypassing intermediate `i32` [`Obs`]
    /// materialisation. Returns `None` when the model does not support it;
    /// when `Some(Ok(n))`, `n` is the number of option rows evaluated and
    /// every written head in `out` is bit for bit identical to encoding with
    /// the model's pinned encoder and calling [`Model::eval`].
    fn eval_view(
        &self,
        _v: &SeatView<'_>,
        _p: Option<&Pending<'_>>,
        _want: Heads,
        _s: &mut Scratch,
        _out: &mut Out<'_>,
    ) -> Option<Result<usize, EvalError>> {
        None
    }
}

/// Equal shares of [`POT`] over `v`'s cells, the remainder one each to the
/// first: the cells sum to [`POT`] exactly.
pub fn equal_shares(v: &mut [i32]) {
    let k = v.len() as i32;
    if k == 0 {
        return;
    }
    let (q, r) = (POT / k, POT % k);
    for (i, c) in v.iter_mut().enumerate() {
        *c = q + i32::from((i as i32) < r);
    }
}

/// The model with no weights: equal shares of [`POT`] in every per-seat head
/// and logit 0 for every option. Exact; the model kit's first passer.
pub struct Uniform {
    info: ModelInfo,
    options: u16,
}

/// [`Uniform`]'s architecture name.
pub const UNIFORM: &str = "uniform";

impl Uniform {
    /// The manifest of a uniform model for `seats` seats over `s`: `value`
    /// (per seat, shares of the pot) and `policy` (per option, logits).
    pub fn heads(seats: u8, s: &Schema) -> Vec<HeadSpec> {
        let head = |name: &str, shape, len, unit, norm| HeadSpec {
            name: name.to_owned(),
            shape,
            len,
            unit,
            norm,
        };
        let options = most(s.options.rows);
        vec![
            head("value", Shape::Seat, seats.into(), Unit::Pot, Norm::Shares),
            head("policy", Shape::Option, options, Unit::Logit, Norm::None),
        ]
    }

    /// The uniform model for `seats` seats over seat encoder `s`, its digest
    /// that of [`Uniform::file`]`(seats, s)`: what [`crate::load`] of that
    /// file builds.
    pub fn new(seats: u8, s: &Schema) -> Uniform {
        let mut info = ModelInfo {
            name: UNIFORM.to_owned(),
            arch: UNIFORM.to_owned(),
            major: 1,
            front: 0,
            digest: 0,
            encoder: s.name.to_owned(),
            encoder_hash: s.hash(),
            vocab: None,
            heads: Uniform::heads(seats, s),
            exact: true,
            scratch: 0,
            gold: None,
        };
        let b = Uniform::write(&info);
        info.digest = crate::file::fnv(b.get(24..).unwrap_or(&[]));
        Uniform {
            info,
            options: most(s.options.rows),
        }
    }

    /// The `gxnet/2` file of [`Uniform::new`]`(seats, s)`.
    pub fn file(seats: u8, s: &Schema) -> Vec<u8> {
        Uniform::write(Uniform::new(seats, s).info())
    }

    fn write(info: &ModelInfo) -> Vec<u8> {
        crate::file::write(&crate::file::Spec {
            info,
            layers: &[],
            extra: &[],
        })
    }

    /// A uniform model with `info`'s manifest over schema `s`, once the
    /// manifest holds only per-seat heads in [`Unit::Pot`] and per-option
    /// logits of `s`'s option bound.
    pub fn from_info(info: ModelInfo, s: &Schema) -> Result<Uniform, String> {
        let options = most(s.options.rows);
        for h in &info.heads {
            let ok = match h.shape {
                Shape::Seat => h.unit == Unit::Pot,
                Shape::Option => h.unit == Unit::Logit && h.len == options,
                Shape::Fixed => false,
            };
            if !ok {
                return Err(h.name.clone());
            }
        }
        Ok(Uniform { info, options })
    }
}

impl Model for Uniform {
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
        if x.n > self.options {
            return Err(EvalError::Obs);
        }
        let mut at = 0;
        for (i, h) in self.info.heads.iter().enumerate() {
            let len = usize::from(h.len);
            let cells = out.cells.get_mut(at..at + len).ok_or(EvalError::Obs)?;
            at += len;
            if !want.has(i) {
                continue;
            }
            match h.shape {
                Shape::Seat => equal_shares(cells),
                _ => cells.iter_mut().take(usize::from(x.n)).for_each(|c| *c = 0),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_call_reports_first_out_of_range_head() {
        let m = Uniform::new(2, &gx_encode::rows::ROWS_2);
        let mut s = Scratch::new(m.info());
        let mut buf = vec![0i32; m.info().out_cells()];
        let out = Out { cells: &mut buf };
        assert_eq!(m.info().heads.len(), 2);
        assert_eq!(
            m.info().check_call(Heads(0b101), &mut s, &out),
            Err(EvalError::Head(2))
        );
    }
}
