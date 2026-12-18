//! Bit-exact direct-mapped object embedding cache for `mlp/3` (`obj_in` + `card_table`).

use gx_encode::rows::{ROWS_2, v3::OBJ3_DIM};
use gx_simd::{Level, ShapeError};

use crate::mlp::{Dense, Table, embed};
use crate::model::hash_obj_row;

const MAX_OBJS: usize = ROWS_2.blocks[2].rows.max();
pub(crate) const MLP3_CACHE_CAP: usize = 1024;
pub(crate) const MLP3_CACHE_DIM: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Entry {
    tag: u64,
    card_key: i32,
    key: [u8; OBJ3_DIM],
    emb: [u8; MLP3_CACHE_DIM],
}

impl Entry {
    const EMPTY: Self = Self {
        tag: 0,
        card_key: 0,
        key: [0; OBJ3_DIM],
        emb: [0; MLP3_CACHE_DIM],
    };
}

/// Direct-mapped cache of `mlp/3` object projections (`d_obj <= 64`) with
/// reusable miss-batching scratch arrays (zero allocation per eval).
#[derive(Clone, Debug)]
pub(crate) struct Mlp3ObjCache {
    pub digest: Option<u64>,
    pub hits: u64,
    pub misses: u64,
    entries: Box<[Entry]>,
    miss_rows: Box<[u8]>,
    miss_keys: Box<[i32]>,
    miss_emb: Box<[u8]>,
    miss_meta: Box<[(u16, u16, u64)]>,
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
    pub(crate) fn new() -> Self {
        Self {
            digest: None,
            hits: 0,
            misses: 0,
            entries: vec![Entry::EMPTY; MLP3_CACHE_CAP].into(),
            miss_rows: vec![0; MAX_OBJS * OBJ3_DIM].into(),
            miss_keys: vec![0; MAX_OBJS].into(),
            miss_emb: vec![0; MAX_OBJS * MLP3_CACHE_DIM].into(),
            miss_meta: vec![(0, 0, 0); MAX_OBJS].into(),
        }
    }

    pub(crate) fn clear(&mut self, digest: Option<u64>) {
        self.entries.iter_mut().for_each(|e| e.tag = 0);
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
        if d > MLP3_CACHE_DIM || digest == 0 {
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
        let nm = self.probe_all((feats, keys, n, d), keyed, dst);
        if nm == 0 {
            return Ok(());
        }
        let (rows, mkeys) = (&self.miss_rows[..nm * OBJ3_DIM], &self.miss_keys[..nm]);
        let memb = &mut self.miss_emb[..nm * d];
        embed(lv, pair, (rows, nm), |m| mkeys[m], &mut acc[..nm * d], memb)?;
        self.scatter_misses(nm, d, dst);
        Ok(())
    }

    fn probe_all(
        &mut self,
        (feats, keys, n, d): (&[u8], &[i32], usize, usize),
        keyed: bool,
        dst: &mut [u8],
    ) -> usize {
        let mut nm = 0usize;
        for i in 0..n {
            let ck = if keyed { keys[i] } else { 0 };
            let row = &feats[i * OBJ3_DIM..(i + 1) * OBJ3_DIM];
            let h = hash_keyed_row(row, ck);
            let (tag, slot) = (h | 1, (h as usize) & (MLP3_CACHE_CAP - 1));
            let e = &self.entries[slot];
            if e.tag == tag && e.card_key == ck && e.key == *row {
                dst[i * d..(i + 1) * d].copy_from_slice(&e.emb[..d]);
                self.hits += 1;
            } else {
                self.miss_rows[nm * OBJ3_DIM..(nm + 1) * OBJ3_DIM].copy_from_slice(row);
                self.miss_keys[nm] = ck;
                self.miss_meta[nm] = (i as u16, slot as u16, tag);
                nm += 1;
                self.misses += 1;
            }
        }
        nm
    }

    fn scatter_misses(&mut self, nm: usize, d: usize, dst: &mut [u8]) {
        for m in 0..nm {
            let (idx, slot, tag) = self.miss_meta[m];
            let (i, emb) = (usize::from(idx), &self.miss_emb[m * d..(m + 1) * d]);
            dst[i * d..(i + 1) * d].copy_from_slice(emb);
            let e = &mut self.entries[usize::from(slot)];
            (e.tag, e.card_key) = (tag, self.miss_keys[m]);
            e.key
                .copy_from_slice(&self.miss_rows[m * OBJ3_DIM..(m + 1) * OBJ3_DIM]);
            e.emb[..d].copy_from_slice(emb);
        }
    }
}
