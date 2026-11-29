//! `TriggerPend`, `TriggerPut`, `DelayedAdd` and `DelayedEnd` folds: the
//! pending area, trigger records, delayed records and the LKI rows pending
//! triggers hold (08 "Data", "Lifetimes"; D1, D17).
//!
//! Row encodings:
//! - `TriggerPend`: `a` is the payload offset of the staged pending record,
//!   12 u16 words holding its 24 spec bytes little-endian. `cause` bit
//!   [`pend::SUBJECT_LKI`] says a 32-word LKI image (64 spec bytes) of the
//!   event's subject follows, and [`pend::SOURCE_LKI`] says one of the
//!   source follows it (or, with [`pend::SOURCE_IS_SUBJECT`], that the
//!   subject's row serves both). The fold takes the lowest free pending row
//!   (08 "Lifetimes"), the lowest free LKI rows, and for a state trigger
//!   (`flags` [`pflag::STATE`]) a trigger record with `on_stack` set (CR 603.8).
//! - `TriggerPut`: `c` is the pending row, `cause` [`put::PUT`] or
//!   [`put::DROP`] (CR 603.3, 603.3d). The row is zeroed and freed and its
//!   LKI references released; a dropped state trigger clears `on_stack`.
//! - `DelayedAdd`: `a` is the payload offset of the staged 12-word delayed
//!   record; the lowest free delayed row takes it (CR 603.7).
//! - `DelayedEnd`: `c` is the delayed row, which must be in use (CR 603.7b, 603.7c).
//!
//! Journal: whole prior rows and free words go to [`region::PENDING`]
//! (targets [`target`]) and LKI rows to [`region::LKI`]; [`restore`] is
//! rollback's side. Nothing panics and nothing allocates.

use super::*;
use crate::store::d01_store_identity_zones::Lki;
use crate::store::d08_triggers::{Delayed, Pending, TrigMark};

/// `TriggerPend.cause` bits.
pub mod pend {
    /// A 32-word LKI image of the subject follows the record.
    pub const SUBJECT_LKI: u8 = 1;
    /// A 32-word LKI image of the source follows (after the subject's).
    pub const SOURCE_LKI: u8 = 2;
    /// The source is the subject: its LKI row serves both.
    pub const SOURCE_IS_SUBJECT: u8 = 4;
}

/// `TriggerPut.cause` values.
pub mod put {
    /// Put on the stack (CR 603.3).
    pub const PUT: u8 = 0;
    /// Removed unplaced (CR 603.3d, 725.1a, 800.4d).
    pub const DROP: u8 = 1;
}

/// `Pending.flags` bits (08-pending.toml: optional, reflexive, state).
pub mod pflag {
    /// "You may" (CR 603.5).
    pub const OPTIONAL: u8 = 1;
    /// A reflexive trigger (CR 603.12).
    pub const REFLEXIVE: u8 = 2;
    /// A state trigger (CR 603.8).
    pub const STATE: u8 = 4;
    /// From a delayed record (CR 603.7).
    pub const DELAYED: u8 = 8;
}

/// "No LKI row" in a pending or delayed record (08-pending.toml).
pub const NO_LKI: u16 = 0xFFFF;

/// u16 words of a staged pending or delayed record.
pub const RECORD_WORDS: usize = 12;
/// u16 words of a staged LKI image.
pub const LKI_WORDS: usize = 32;

/// Journal targets under [`region::PENDING`].
pub mod target {
    /// Pending rows (offset = row x 24).
    pub const PENDING: u16 = 0;
    /// Pending free words (offset = 4 x word).
    pub const PENDING_FREE: u16 = 1;
    /// Delayed rows.
    pub const DELAYED: u16 = 2;
    /// Delayed free words.
    pub const DELAYED_FREE: u16 = 3;
    /// Trigger records (offset = row x 8).
    pub const MARKS: u16 = 4;
    /// Trigger record free words.
    pub const MARKS_FREE: u16 = 5;
    /// LKI rows, under [`region::LKI`](crate::journal::region::LKI) (offset = row x 64).
    pub const LKI: u16 = 0;
    /// LKI free words, under `region::LKI`.
    pub const LKI_FREE: u16 = 1;
}

// ---------------------------------------------------------------- bytes

struct W<'a> {
    b: &'a mut [u8],
    at: usize,
}
impl W<'_> {
    fn put(&mut self, x: &[u8]) {
        if let Some(d) = self.b.get_mut(self.at..self.at + x.len()) {
            d.copy_from_slice(x);
        }
        self.at += x.len();
    }
}
struct R<'a> {
    b: &'a [u8],
    at: usize,
}
impl R<'_> {
    fn n<const K: usize>(&mut self) -> [u8; K] {
        let mut o = [0u8; K];
        if let Some(s) = self.b.get(self.at..self.at + K) {
            o.copy_from_slice(s);
        }
        self.at += K;
        o
    }
    fn u8(&mut self) -> u8 {
        self.n::<1>()[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.n())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.n())
    }
}

/// A pending record as its 24 spec bytes.
pub fn pending_to_bytes(p: &Pending) -> [u8; Pending::SIZE] {
    let mut b = [0u8; Pending::SIZE];
    let mut w = W { b: &mut b, at: 0 };
    w.put(&p.source.to_le_bytes());
    w.put(&p.subject.to_le_bytes());
    w.put(&p.ability.to_le_bytes());
    w.put(&p.amount.to_le_bytes());
    w.put(&p.batch.to_le_bytes());
    w.put(&p.source_lki.to_le_bytes());
    w.put(&p.subject_lki.to_le_bytes());
    w.put(&[p.controller, p.flags]);
    w.put(&p.reserve.to_le_bytes());
    b
}

/// A pending record from its 24 spec bytes.
pub fn pending_from_bytes(b: &[u8]) -> Pending {
    let mut r = R { b, at: 0 };
    Pending {
        source: r.u32(),
        subject: r.u32(),
        ability: r.u16(),
        amount: r.u16(),
        batch: r.u16(),
        source_lki: r.u16(),
        subject_lki: r.u16(),
        controller: r.u8(),
        flags: r.u8(),
        reserve: r.u32(),
    }
}

/// A delayed record as its 24 spec bytes.
pub fn delayed_to_bytes(p: &Delayed) -> [u8; Delayed::SIZE] {
    let mut b = [0u8; Delayed::SIZE];
    let mut w = W { b: &mut b, at: 0 };
    w.put(&p.source.to_le_bytes());
    w.put(&p.named.to_le_bytes());
    w.put(&p.routine.to_le_bytes());
    w.put(&p.subject_filter.to_le_bytes());
    w.put(&p.named_lki.to_le_bytes());
    w.put(&p.expires.to_le_bytes());
    w.put(&[p.kind, p.qualifier, p.controller, p.flags]);
    w.put(&p.reserve.to_le_bytes());
    b
}

/// A delayed record from its 24 spec bytes.
pub fn delayed_from_bytes(b: &[u8]) -> Delayed {
    let mut r = R { b, at: 0 };
    Delayed {
        source: r.u32(),
        named: r.u32(),
        routine: r.u16(),
        subject_filter: r.u16(),
        named_lki: r.u16(),
        expires: r.u16(),
        kind: r.u8(),
        qualifier: r.u8(),
        controller: r.u8(),
        flags: r.u8(),
        reserve: r.u32(),
    }
}

fn mark_to_bytes(m: &TrigMark) -> [u8; TrigMark::SIZE] {
    let mut b = [0u8; TrigMark::SIZE];
    let mut w = W { b: &mut b, at: 0 };
    w.put(&m.source.to_le_bytes());
    w.put(&m.ability.to_le_bytes());
    w.put(&m.bits_last_turn.to_le_bytes());
    b
}

fn mark_from_bytes(b: &[u8]) -> TrigMark {
    let mut r = R { b, at: 0 };
    TrigMark {
        source: r.u32(),
        ability: r.u16(),
        bits_last_turn: r.u16(),
    }
}

/// An LKI record as its 64 spec bytes.
pub fn lki_to_bytes(l: &Lki) -> [u8; Lki::SIZE] {
    let mut b = [0u8; Lki::SIZE];
    let mut w = W { b: &mut b, at: 0 };
    w.put(&l.old.to_le_bytes());
    w.put(&l.new_ref.to_le_bytes());
    w.put(&[l.from, l.to, l.bits_owner, l.refs]);
    w.put(&l.cause.to_le_bytes());
    w.put(&l.chars_copy);
    b
}

/// An LKI record from its 64 spec bytes.
pub fn lki_from_bytes(b: &[u8]) -> Lki {
    let mut r = R { b, at: 0 };
    Lki {
        old: r.u32(),
        new_ref: r.u32(),
        from: r.u8(),
        to: r.u8(),
        bits_owner: r.u8(),
        refs: r.u8(),
        cause: r.u32(),
        chars_copy: r.n(),
    }
}

/// Stages `b` as u16 words into `out` (little-endian pairs); false if short.
pub fn bytes_to_words(b: &[u8], out: &mut [u16]) -> bool {
    let Some(dst) = out.get_mut(..b.len() / 2) else {
        return false;
    };
    for (x, pair) in dst.iter_mut().zip(b.as_chunks::<2>().0) {
        *x = u16::from_le_bytes(*pair);
    }
    true
}

fn words_to_bytes<const K: usize>(w: &[u16]) -> Option<[u8; K]> {
    let mut b = [0u8; K];
    let src = w.get(..K / 2)?;
    for (pair, x) in b.as_chunks_mut::<2>().0.iter_mut().zip(src) {
        *pair = x.to_le_bytes();
    }
    Some(b)
}

fn is_free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_none_or(|w| w & (1 << (i % 32)) != 0)
}

fn lowest_free(words: &[u32], rows: usize) -> Option<usize> {
    (0..rows).find(|&i| is_free(words, i))
}

fn full(need: u32) -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::Record,
        need,
        free: 0,
    })
}

// ---------------------------------------------------------------- folds

impl<B: MarkOps> Regions<'_, B> {
    fn save_row(
        &mut self,
        reg: u8,
        t: u16,
        off: usize,
        b: &[u8],
        ev: u16,
    ) -> Result<(), EmitError> {
        if self.mb.is_open() {
            self.save(reg, t, off, b, ev)?;
        }
        Ok(())
    }

    fn free_word(&mut self, t: u16, word: usize, ev: u16) -> Result<(), EmitError> {
        let (reg, w) = match t {
            target::PENDING_FREE => (region::PENDING, self.pending_free.get(word)),
            target::DELAYED_FREE => (region::PENDING, self.delayed_free.get(word)),
            target::MARKS_FREE => (region::PENDING, self.trig_free.get(word)),
            _ => (region::LKI, self.lki_free.get(word)),
        };
        let w = *w.ok_or(EmitError::Capacity(CapacityExceeded {
            what: Capacity::Record,
            need: 1,
            free: 0,
        }))?;
        self.save_row(reg, t, 4 * word, &w.to_le_bytes(), ev)
    }

    fn set_bit(&mut self, t: u16, i: usize, free: bool) {
        let words = match t {
            target::PENDING_FREE => &mut *self.pending_free,
            target::DELAYED_FREE => &mut *self.delayed_free,
            target::MARKS_FREE => &mut *self.trig_free,
            _ => &mut *self.lki_free,
        };
        if let Some(w) = words.get_mut(i / 32) {
            if free {
                *w |= 1 << (i % 32);
            } else {
                *w &= !(1 << (i % 32));
            }
        }
    }

    /// Writes LKI image `img` to the lowest free LKI row with `refs` holders.
    fn lki_take(&mut self, img: &[u16], refs: u8, ev: u16) -> Result<u16, EmitError> {
        let b =
            words_to_bytes::<{ Lki::SIZE }>(img).ok_or(EmitError::BadOperand(K::TriggerPend))?;
        let row = lowest_free(self.lki_free, self.lki.len()).ok_or(full(1))?;
        let mut rec = lki_from_bytes(&b);
        rec.refs = refs;
        let prior = self.lki.get(row).map(lki_to_bytes).ok_or(full(1))?;
        self.save_row(region::LKI, target::LKI, Lki::SIZE * row, &prior, ev)?;
        self.free_word(target::LKI_FREE, row / 32, ev)?;
        self.set_bit(target::LKI_FREE, row, false);
        if let Some(x) = self.lki.get_mut(row) {
            *x = rec;
        }
        Ok(row as u16)
    }

    /// Drops one holder of LKI row `row`; the last frees it (D17).
    fn lki_release(&mut self, row: u16, ev: u16) -> Result<(), EmitError> {
        let k = row as usize;
        if row == NO_LKI || is_free(self.lki_free, k) {
            return Ok(());
        }
        let Some(prior) = self.lki.get(k).copied() else {
            return Ok(());
        };
        self.save_row(
            region::LKI,
            target::LKI,
            Lki::SIZE * k,
            &lki_to_bytes(&prior),
            ev,
        )?;
        if prior.refs <= 1 {
            self.free_word(target::LKI_FREE, k / 32, ev)?;
            self.set_bit(target::LKI_FREE, k, true);
            if let Some(x) = self.lki.get_mut(k) {
                *x = Lki::ZERO;
            }
        } else if let Some(x) = self.lki.get_mut(k) {
            x.refs -= 1;
        }
        Ok(())
    }

    /// The trigger record of (`source`, `ability`), if any.
    fn mark_of(&self, source: u32, ability: u16) -> Option<usize> {
        (0..self.trig_records.len()).find(|&i| {
            !is_free(self.trig_free, i)
                && self
                    .trig_records
                    .get(i)
                    .is_some_and(|m| m.source == source && m.ability == ability)
        })
    }

    pub(super) fn set_on_stack(
        &mut self,
        source: u32,
        ability: u16,
        on: bool,
        ev: u16,
    ) -> Result<(), EmitError> {
        let row = match self.mark_of(source, ability) {
            Some(r) => r,
            None if !on => return Ok(()),
            None => {
                let r = lowest_free(self.trig_free, self.trig_records.len()).ok_or(full(1))?;
                self.free_word(target::MARKS_FREE, r / 32, ev)?;
                self.set_bit(target::MARKS_FREE, r, false);
                r
            }
        };
        let prior = self.trig_records.get(row).copied().ok_or(full(1))?;
        self.save_row(
            region::PENDING,
            target::MARKS,
            TrigMark::SIZE * row,
            &mark_to_bytes(&prior),
            ev,
        )?;
        if let Some(m) = self.trig_records.get_mut(row) {
            if on && m.source != source {
                *m = TrigMark::ZERO;
            }
            m.source = source;
            m.ability = ability;
            m.set_on_stack(u8::from(on));
        }
        Ok(())
    }

    /// `TriggerPend` (CR 603.2, 603.3a; 08 "Observe").
    pub(super) fn fold_trigger_pend(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::TriggerPend);
        let at = ev.a as usize;
        let words = payload.get(at..).ok_or(bad)?;
        let b = words_to_bytes::<{ Pending::SIZE }>(words).ok_or(bad)?;
        let mut p = pending_from_bytes(&b);
        let row = lowest_free(self.pending_free, self.pending.len()).ok_or(full(1))?;
        let need_lki = u32::from(ev.cause & pend::SUBJECT_LKI != 0)
            + u32::from(ev.cause & pend::SOURCE_LKI != 0);
        let free_lki = (0..self.lki.len())
            .filter(|&i| is_free(self.lki_free, i))
            .count();
        if (free_lki as u32) < need_lki {
            return Err(full(need_lki));
        }
        let mut next = RECORD_WORDS;
        p.subject_lki = NO_LKI;
        p.source_lki = NO_LKI;
        if ev.cause & pend::SUBJECT_LKI != 0 {
            let both = ev.cause & pend::SOURCE_IS_SUBJECT != 0;
            let img = words.get(next..).ok_or(bad)?;
            p.subject_lki = self.lki_take(img, if both { 2 } else { 1 }, ev.batch)?;
            if both {
                p.source_lki = p.subject_lki;
            }
            next += LKI_WORDS;
        }
        if ev.cause & pend::SOURCE_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            p.source_lki = self.lki_take(img, 1, ev.batch)?;
        }
        let prior = self.pending.get(row).map(pending_to_bytes).ok_or(full(1))?;
        self.save_row(
            region::PENDING,
            target::PENDING,
            Pending::SIZE * row,
            &prior,
            ev.batch,
        )?;
        self.free_word(target::PENDING_FREE, row / 32, ev.batch)?;
        self.set_bit(target::PENDING_FREE, row, false);
        if p.flags & pflag::STATE != 0 {
            self.set_on_stack(p.source, p.ability, true, ev.batch)?;
        }
        if let Some(x) = self.pending.get_mut(row) {
            *x = p;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `TriggerPut` (CR 603.3, 603.3d).
    pub(super) fn fold_trigger_put(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::TriggerPut);
        let row = ev.c() as usize;
        if row >= self.pending.len() || is_free(self.pending_free, row) || ev.cause > put::DROP {
            return Err(bad);
        }
        let p = self.pending.get(row).copied().ok_or(bad)?;
        self.save_row(
            region::PENDING,
            target::PENDING,
            Pending::SIZE * row,
            &pending_to_bytes(&p),
            ev.batch,
        )?;
        self.free_word(target::PENDING_FREE, row / 32, ev.batch)?;
        self.lki_release(p.subject_lki, ev.batch)?;
        if p.source_lki != p.subject_lki {
            self.lki_release(p.source_lki, ev.batch)?;
        }
        if p.flags & pflag::STATE != 0 && ev.cause == put::DROP {
            self.set_on_stack(p.source, p.ability, false, ev.batch)?;
        }
        self.set_bit(target::PENDING_FREE, row, true);
        if let Some(x) = self.pending.get_mut(row) {
            *x = Pending::ZERO;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `DelayedAdd` (CR 603.7).
    pub(super) fn fold_delayed_add(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::DelayedAdd);
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let b = words_to_bytes::<{ Delayed::SIZE }>(words).ok_or(bad)?;
        let rec = delayed_from_bytes(&b);
        let row = lowest_free(self.delayed_free, self.delayed.len()).ok_or(full(1))?;
        let prior = self.delayed.get(row).map(delayed_to_bytes).ok_or(full(1))?;
        self.save_row(
            region::PENDING,
            target::DELAYED,
            Delayed::SIZE * row,
            &prior,
            ev.batch,
        )?;
        self.free_word(target::DELAYED_FREE, row / 32, ev.batch)?;
        self.set_bit(target::DELAYED_FREE, row, false);
        if let Some(x) = self.delayed.get_mut(row) {
            *x = rec;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `DelayedEnd` (CR 603.7b, 603.7c).
    pub(super) fn fold_delayed_end(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::DelayedEnd);
        let row = ev.c() as usize;
        if row >= self.delayed.len() || is_free(self.delayed_free, row) {
            return Err(bad);
        }
        let rec = self.delayed.get(row).copied().ok_or(bad)?;
        self.save_row(
            region::PENDING,
            target::DELAYED,
            Delayed::SIZE * row,
            &delayed_to_bytes(&rec),
            ev.batch,
        )?;
        self.free_word(target::DELAYED_FREE, row / 32, ev.batch)?;
        self.lki_release(rec.named_lki, ev.batch)?;
        self.set_bit(target::DELAYED_FREE, row, true);
        if let Some(x) = self.delayed.get_mut(row) {
            *x = Delayed::ZERO;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}

// ---------------------------------------------------------------- restore

fn put_word(words: &mut [u32], off: usize, p: &[u8]) -> bool {
    match (words.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
        (Some(w), Ok(v)) if off.is_multiple_of(4) => {
            *w = u32::from_le_bytes(v);
            true
        }
        _ => false,
    }
}

fn row_of(off: usize, len: usize, size: usize) -> Option<usize> {
    (off.is_multiple_of(size) && len == size).then_some(off / size)
}

/// Rollback's side: writes prior bytes `p` at `off` of table `t` in region `reg`.
pub(super) fn restore<B: MarkOps>(
    r: &mut Regions<'_, B>,
    reg: u8,
    t: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if reg == region::LKI {
        return match t {
            target::LKI => row_of(off, p.len(), Lki::SIZE)
                .and_then(|k| r.lki.get_mut(k))
                .map(|x| *x = lki_from_bytes(p))
                .is_some(),
            _ => put_word(r.lki_free, off, p),
        };
    }
    match t {
        target::PENDING => row_of(off, p.len(), Pending::SIZE)
            .and_then(|k| r.pending.get_mut(k))
            .map(|x| *x = pending_from_bytes(p))
            .is_some(),
        target::DELAYED => row_of(off, p.len(), Delayed::SIZE)
            .and_then(|k| r.delayed.get_mut(k))
            .map(|x| *x = delayed_from_bytes(p))
            .is_some(),
        target::MARKS => row_of(off, p.len(), TrigMark::SIZE)
            .and_then(|k| r.trig_records.get_mut(k))
            .map(|x| *x = mark_from_bytes(p))
            .is_some(),
        target::PENDING_FREE => put_word(r.pending_free, off, p),
        target::DELAYED_FREE => put_word(r.delayed_free, off, p),
        target::MARKS_FREE => put_word(r.trig_free, off, p),
        _ => false,
    }
}
