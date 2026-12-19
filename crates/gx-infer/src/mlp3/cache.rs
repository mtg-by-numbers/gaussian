//! Bit-exact direct-mapped object embedding cache for `mlp/3` (`obj_in` + `card_table`).

use gx_encode::rows::{
    ROWS_2,
    v3::{OBJ3_CARDLIB_DIM, OBJ3_DIM},
};
use gx_simd::{Level, ShapeError};

use crate::mlp::{Dense, Table, embed};
use crate::model::hash_obj_row;

const MAX_OBJS: usize = ROWS_2.blocks[2].rows.max();
pub(crate) const MLP3_CACHE_CAP: usize = 1024;
pub(crate) const MLP3_CACHE_DIM: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Entry<const W: usize> {
    tag: u64,
    card_key: i32,
    key: [u8; W],
    emb: [u8; MLP3_CACHE_DIM],
}

// Preserve the exact 152-byte entry size for 72B `front = 3/4/5` paths.
const _: () = assert!(core::mem::size_of::<Entry<OBJ3_DIM>>() == 152);

impl<const W: usize> Entry<W> {
    const EMPTY: Self = Self {
        tag: 0,
        card_key: 0,
        key: [0; W],
        emb: [0; MLP3_CACHE_DIM],
    };
}

#[derive(Clone, Debug)]
struct Bank<const W: usize> {
    entries: Box<[Entry<W>]>,
    miss_rows: Box<[u8]>,
    miss_keys: Box<[i32]>,
    miss_emb: Box<[u8]>,
    miss_meta: Box<[(u16, u16, u64)]>,
}

impl<const W: usize> Bank<W> {
    fn new() -> Self {
        Self {
            entries: vec![Entry::<W>::EMPTY; MLP3_CACHE_CAP].into(),
            miss_rows: vec![0; MAX_OBJS * W].into(),
            miss_keys: vec![0; MAX_OBJS].into(),
            miss_emb: vec![0; MAX_OBJS * MLP3_CACHE_DIM].into(),
            miss_meta: vec![(0, 0, 0); MAX_OBJS].into(),
        }
    }

    fn clear(&mut self) {
        self.entries.iter_mut().for_each(|e| e.tag = 0);
    }

    fn probe_all(
        &mut self,
        (feats, keys, n, d, row_w): (&[u8], &[i32], usize, usize, usize),
        keyed: bool,
        stats: &mut (u64, u64),
        dst: &mut [u8],
    ) -> usize {
        let mut nm = 0usize;
        for i in 0..n {
            let ck = if keyed { keys[i] } else { 0 };
            let row = &feats[i * row_w..(i + 1) * row_w];
            let h = hash_keyed_row(row, ck);
            let (tag, slot) = (h | 1, (h as usize) & (MLP3_CACHE_CAP - 1));
            let e = &self.entries[slot];
            if e.tag == tag && e.card_key == ck && &e.key[..row_w] == row {
                dst[i * d..(i + 1) * d].copy_from_slice(&e.emb[..d]);
                stats.0 += 1;
            } else {
                self.miss_rows[nm * row_w..(nm + 1) * row_w].copy_from_slice(row);
                self.miss_keys[nm] = ck;
                self.miss_meta[nm] = (i as u16, slot as u16, tag);
                nm += 1;
                stats.1 += 1;
            }
        }
        nm
    }

    fn scatter_misses(&mut self, nm: usize, d: usize, row_w: usize, dst: &mut [u8]) {
        for m in 0..nm {
            let (idx, slot, tag) = self.miss_meta[m];
            let (i, emb) = (usize::from(idx), &self.miss_emb[m * d..(m + 1) * d]);
            dst[i * d..(i + 1) * d].copy_from_slice(emb);
            let e = &mut self.entries[usize::from(slot)];
            (e.tag, e.card_key) = (tag, self.miss_keys[m]);
            e.key[..row_w].copy_from_slice(&self.miss_rows[m * row_w..(m + 1) * row_w]);
            e.emb[..d].copy_from_slice(emb);
        }
    }

    fn run(
        &mut self,
        lv: Level,
        pair: (&Dense, &Table),
        (feats, keys, n, d, row_w): (&[u8], &[i32], usize, usize, usize),
        stats: &mut (u64, u64),
        acc: &mut [i32],
        dst: &mut [u8],
    ) -> Result<(), ShapeError> {
        let keyed = pair.1.rows() > 0;
        let nm = self.probe_all((feats, keys, n, d, row_w), keyed, stats, dst);
        if nm == 0 {
            return Ok(());
        }
        let (rows, mkeys) = (&self.miss_rows[..nm * row_w], &self.miss_keys[..nm]);
        let memb = &mut self.miss_emb[..nm * d];
        embed(lv, pair, (rows, nm), |m| mkeys[m], &mut acc[..nm * d], memb)?;
        self.scatter_misses(nm, d, row_w, dst);
        Ok(())
    }
}

#[derive(Clone, Debug)]
enum Store {
    W72(Bank<OBJ3_DIM>),
    W136(Bank<OBJ3_CARDLIB_DIM>),
}

/// Direct-mapped cache of `mlp/3` object projections (`d_obj <= 64`) with
/// reusable miss-batching scratch arrays (zero allocation per eval).
///
/// Uses the compact 72-byte bank for `front = 3/4/5` and allocates the
/// 136-byte bank only for `front = 6/7` (`CardLib`).
#[derive(Clone, Debug)]
pub(crate) struct Mlp3ObjCache {
    pub digest: Option<u64>,
    pub hits: u64,
    pub misses: u64,
    store: Store,
}

#[inline]
fn hash_keyed_row(row: &[u8], card_key: i32) -> u64 {
    let mut h = hash_obj_row(row);
    if card_key != 0 {
        h ^= (card_key as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^= h >> 31;
    }
    h
}

impl Mlp3ObjCache {
    pub(crate) fn new(wide: bool) -> Self {
        Self {
            digest: None,
            hits: 0,
            misses: 0,
            store: if wide {
                Store::W136(Bank::new())
            } else {
                Store::W72(Bank::new())
            },
        }
    }

    #[inline]
    pub(crate) fn is_wide(&self) -> bool {
        matches!(self.store, Store::W136(_))
    }

    pub(crate) fn ensure_wide(&mut self) {
        if !self.is_wide() {
            self.store = Store::W136(Bank::new());
            self.digest = None;
        }
    }

    pub(crate) fn clear(&mut self, digest: Option<u64>) {
        match &mut self.store {
            Store::W72(b) => b.clear(),
            Store::W136(b) => b.clear(),
        }
        self.digest = digest;
    }

    pub(crate) fn embed_cached(
        &mut self,
        lv: Level,
        digest: u64,
        pair: (&Dense, &Table),
        (feats, keys, n, d): (&[u8], &[i32], usize, usize),
        acc: &mut [i32],
        dst: &mut [u8],
    ) -> Result<(), ShapeError> {
        let keyed = pair.1.rows() > 0;
        let row_w = pair.0.k;
        let fits = match &self.store {
            Store::W72(_) => row_w <= OBJ3_DIM,
            Store::W136(_) => row_w <= OBJ3_CARDLIB_DIM,
        };
        if d > MLP3_CACHE_DIM || !fits || digest == 0 {
            return embed(
                lv,
                pair,
                (feats, n),
                |i| if keyed { keys[i] } else { 0 },
                acc,
                dst,
            );
        }
        if self.digest != Some(digest) {
            self.clear(Some(digest));
        }
        let mut stats = (self.hits, self.misses);
        let res = match &mut self.store {
            Store::W72(b) => b.run(lv, pair, (feats, keys, n, d, row_w), &mut stats, acc, dst),
            Store::W136(b) => b.run(lv, pair, (feats, keys, n, d, row_w), &mut stats, acc, dst),
        };
        (self.hits, self.misses) = stats;
        res
    }
}
