//! The store's LKI spill pool (D17, D-ARCH1): the facts word of an object
//! that left with one, and the pool's free list.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("LKI spill
//! pool") and [lki.toml](../../../../../docs/hld/layouts/lki.toml). A fresh
//! LKI row whose object had a nonzero facts word takes one entry
//! (`layouts/06-lki-spill.toml`), kind [`lki_spill_kind::FACTS`], and the
//! copied `chars` entry's `spill` field names it as `id + 1` (0 none, as a
//! derived spill chain uses `END` for the end). The row is shared by every
//! holder of one departed object, so the word is stored once; the fold that
//! frees the row (its reference count reaches zero) returns its chain to the
//! header's free list.
//!
//! Journal (all or nothing, as every fold here): the pool header's 8 bytes at
//! offset 0 and each entry's 16 bytes at `16 x id`, under
//! [`region::LKI`](crate::journal::region::LKI) with target
//! [`target::LKI_SPILL`].

use super::*;
use crate::facts::{self as reg, WORDS, lki_spill_kind};
use crate::store::d06_layers::{ChEntry, LkiSpill, LkiSpillPool};
use crate::zone::END;

/// Most spill entries one fold takes: a subject, a source and one per group
/// member ([`stack_word::MAX_RUN`]).
pub(in crate::event::emit) const MAX_SPILL: usize = 2 + stack_word::MAX_RUN;

/// Byte offset of the copied `chars` entry's `spill` field, which names the
/// row's chain in the store's pool (never a derived id).
const SPILL: usize = core::mem::offset_of!(ChEntry, spill);

/// The spill entries one fold takes, in take order, from the pool's free list
/// as the fold found it: planned and journalled by [`Regions::spill_reserve`],
/// then written by [`Regions::lki_spill_take`].
pub(in crate::event::emit) struct Spills {
    ids: [u16; MAX_SPILL],
    /// Entries planned so far.
    n: usize,
    /// Entries taken so far.
    at: usize,
    /// The free-list head after the planned entries.
    tail: u16,
    /// Whether the free list's head has been read.
    started: bool,
    /// Whether the header's prior bytes are journalled.
    header: bool,
}

impl Spills {
    pub(in crate::event::emit) const EMPTY: Self = Self {
        ids: [END; MAX_SPILL],
        n: 0,
        at: 0,
        tail: END,
        started: false,
        header: false,
    };
}

fn pool_full() -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::Pool,
        need: 1,
        free: 0,
    })
}

/// An entry as its 16 spec bytes.
fn entry_to_bytes(e: &LkiSpill) -> [u8; LkiSpill::SIZE] {
    let mut b = [0u8; LkiSpill::SIZE];
    b[0..2].copy_from_slice(&e.next.to_le_bytes());
    b[2] = e.kind;
    b[3] = e.count;
    for (pair, x) in b[4..].as_chunks_mut::<2>().0.iter_mut().zip(e.items) {
        *pair = x.to_le_bytes();
    }
    b
}

/// An entry from its 16 spec bytes.
fn entry_from_bytes(b: &[u8]) -> Option<LkiSpill> {
    let p = b.get(..LkiSpill::SIZE)?;
    let mut items = [0u16; 6];
    let rest = p.get(4..)?;
    for (x, pair) in items.iter_mut().zip(rest.as_chunks::<2>().0) {
        *x = u16::from_le_bytes(*pair);
    }
    let at = |i: usize| p.get(i).copied().unwrap_or(0);
    Some(LkiSpill {
        next: u16::from_le_bytes([at(0), at(1)]),
        kind: at(2),
        count: at(3),
        items,
    })
}

/// The pool header as its 8 spec bytes.
fn pool_to_bytes(h: &LkiSpillPool) -> [u8; LkiSpillPool::SIZE] {
    let mut b = [0u8; LkiSpillPool::SIZE];
    b[0..2].copy_from_slice(&h.free.to_le_bytes());
    b[2..4].copy_from_slice(&h.used.to_le_bytes());
    b[4..6].copy_from_slice(&h.high.to_le_bytes());
    b[6..8].copy_from_slice(&h.reserve.to_le_bytes());
    b
}

/// The rollback side of [`pool_to_bytes`].
fn pool_from_bytes(b: &[u8]) -> Option<LkiSpillPool> {
    let p = b.get(..LkiSpillPool::SIZE)?;
    let at = |i: usize| p.get(i).copied().unwrap_or(0);
    Some(LkiSpillPool {
        free: u16::from_le_bytes([at(0), at(1)]),
        used: u16::from_le_bytes([at(2), at(3)]),
        high: u16::from_le_bytes([at(4), at(5)]),
        reserve: u16::from_le_bytes([at(6), at(7)]),
    })
}

/// The first entry of `l`'s spill chain in the store's pool (its `spill`
/// field, `id + 1`, 0 for none), or `END`.
pub fn chain_head(l: &Lki) -> u16 {
    u16::from_le_bytes([l.chars_copy[SPILL], l.chars_copy[SPILL + 1]])
        .checked_sub(1)
        .unwrap_or(END)
}

/// The facts word LKI row `l` holds in the store's `spill` pool, or none: the
/// entry of kind [`lki_spill_kind::FACTS`] at the head of its chain.
pub fn lki_row_facts(l: &Lki, spill: &[LkiSpill]) -> Option<u64> {
    let e = spill.get(usize::from(chain_head(l)))?;
    if e.kind != lki_spill_kind::FACTS || usize::from(e.count) != WORDS {
        return None;
    }
    reg::from_words(&e.items)
}

impl<B: MarkOps> Regions<'_, B> {
    /// Plans `need` more spill entries for the fold's [`Spills`], journaling
    /// the pool header once and each planned entry.
    pub(in crate::event::emit) fn spill_reserve(
        &mut self,
        s: &mut Spills,
        need: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if need == 0 {
            return Ok(());
        }
        if s.n + need > MAX_SPILL {
            return Err(pool_full());
        }
        let mut got = [END; MAX_SPILL];
        let mut at = if s.started {
            s.tail
        } else {
            self.lki_spill_pool.free
        };
        let mut n = 0usize;
        while n < need {
            let Some(e) = self.lki_spill.get(usize::from(at)) else {
                return Err(pool_full());
            };
            if let Some(dst) = got.get_mut(n) {
                *dst = at;
            }
            at = e.next;
            n += 1;
            if n < need && at == END {
                return Err(pool_full());
            }
        }
        if self.mb.is_open() {
            if !s.header {
                let h = pool_to_bytes(self.lki_spill_pool);
                self.save::<{ region::LKI }>(target::LKI_SPILL, 0, &h, ev)?;
            }
            for &id in got.iter().take(need) {
                let b = self
                    .lki_spill
                    .get(usize::from(id))
                    .map(entry_to_bytes)
                    .ok_or_else(pool_full)?;
                self.save::<{ region::LKI }>(
                    target::LKI_SPILL,
                    LkiSpill::SIZE * usize::from(id),
                    &b,
                    ev,
                )?;
            }
        }
        s.header = true;
        s.started = true;
        s.tail = at;
        for &id in got.iter().take(need) {
            if let Some(dst) = s.ids.get_mut(s.n) {
                *dst = id;
            }
            s.n += 1;
        }
        Ok(())
    }

    /// Takes the next planned spill entry for facts word `w`: writes the
    /// entry, advances the free list and raises `used` and `high`. Returns
    /// the entry's id, or `END` when the plan is used up.
    pub(in crate::event::emit) fn lki_spill_take(&mut self, s: &mut Spills, w: u64) -> u16 {
        let Some(&id) = s.ids.get(s.at).filter(|_| s.at < s.n) else {
            return END;
        };
        s.at += 1;
        let next = if s.at < s.n {
            s.ids.get(s.at).copied().unwrap_or(s.tail)
        } else {
            s.tail
        };
        let h = &mut *self.lki_spill_pool;
        h.free = next;
        h.used = h.used.saturating_add(1);
        if h.high < h.used {
            h.high = h.used;
        }
        let w = reg::to_words(w);
        if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
            *e = LkiSpill {
                next: END,
                kind: lki_spill_kind::FACTS,
                count: WORDS as u8,
                items: [w[0], w[1], w[2], w[3], 0, 0],
            };
        }
        id
    }

    /// The entry ids of `row`'s spill chain.
    fn spill_chain(&self, row: usize) -> ([u16; MAX_SPILL], usize) {
        let mut ids = [END; MAX_SPILL];
        let Some(l) = self.lki.get(row) else {
            return (ids, 0);
        };
        let len = self.lki_spill.len();
        let mut n = 0usize;
        let mut id = chain_head(l);
        while id != END && n < ids.len() && n <= len {
            if let Some(dst) = ids.get_mut(n) {
                *dst = id;
            }
            n += 1;
            match self.lki_spill.get(usize::from(id)) {
                Some(e) => id = e.next,
                None => break,
            }
        }
        (ids, n)
    }

    /// Journals the entries [`Self::lki_spill_free_put`] frees for row `row`
    /// and the pool header, before [`Self::lki_release_put`] zeroes the row.
    pub(super) fn lki_spill_free_save(&mut self, row: usize, ev: u16) -> Result<(), EmitError> {
        let (ids, n) = self.spill_chain(row);
        if n == 0 || !self.mb.is_open() {
            return Ok(());
        }
        let h = pool_to_bytes(self.lki_spill_pool);
        self.save::<{ region::LKI }>(target::LKI_SPILL, 0, &h, ev)?;
        for &id in ids.iter().take(n) {
            let b = self
                .lki_spill
                .get(usize::from(id))
                .map(entry_to_bytes)
                .unwrap_or([0; LkiSpill::SIZE]);
            self.save::<{ region::LKI }>(
                target::LKI_SPILL,
                LkiSpill::SIZE * usize::from(id),
                &b,
                ev,
            )?;
        }
        Ok(())
    }

    /// Returns row `row`'s spill chain to the free list, lowering `used`.
    pub(super) fn lki_spill_free_put(&mut self, row: usize) {
        let (ids, n) = self.spill_chain(row);
        for &id in ids.iter().take(n) {
            let free = self.lki_spill_pool.free;
            if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
                e.next = free;
            }
            self.lki_spill_pool.free = id;
            self.lki_spill_pool.used = self.lki_spill_pool.used.saturating_sub(1);
        }
    }
}

/// Rollback of one [`target::LKI_SPILL`] record: the header's 8 bytes at
/// offset 0, or an entry at `16 x id`.
pub(in crate::event::emit) fn restore<B: MarkOps>(
    r: &mut Regions<'_, B>,
    off: usize,
    p: &[u8],
) -> bool {
    if p.len() == LkiSpillPool::SIZE {
        let (Some(h), 0) = (pool_from_bytes(p), off) else {
            return false;
        };
        *r.lki_spill_pool = h;
        return true;
    }
    if !off.is_multiple_of(LkiSpill::SIZE) {
        return false;
    }
    let Some(e) = entry_from_bytes(p) else {
        return false;
    };
    match r.lki_spill.get_mut(off / LkiSpill::SIZE) {
        Some(x) => {
            *x = e;
            true
        }
        None => false,
    }
}
