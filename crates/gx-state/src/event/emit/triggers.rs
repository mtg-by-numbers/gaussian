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

/// Two LKI images of one departure: equal in every field but `refs`.
fn same_lki(a: &[u8; Lki::SIZE], b: &[u8; Lki::SIZE]) -> bool {
    let (x, mut y) = (lki_from_bytes(a), lki_from_bytes(b));
    y.refs = x.refs;
    x == y
}

/// The lowest free row below `rows`: a word at a time, by trailing zeros
/// (08 "Placement"); a row past the words reads as free, as [`is_free`].
fn lowest_free(words: &[u32], rows: usize) -> Option<usize> {
    lowest_free_but(words, rows, None)
}

/// [`lowest_free`], never `skip`.
fn lowest_free_but(words: &[u32], rows: usize, skip: Option<usize>) -> Option<usize> {
    let found = words.iter().enumerate().find_map(|(k, &w)| {
        let w = match skip {
            Some(s) if s / 32 == k => w & !(1u32 << (s % 32)),
            _ => w,
        };
        (w != 0).then(|| 32 * k + w.trailing_zeros() as usize)
    });
    match found {
        Some(i) => (i < rows).then_some(i),
        None => {
            let past = 32 * words.len();
            let past = if skip == Some(past) { past + 1 } else { past };
            (past < rows).then_some(past)
        }
    }
}

/// A trigger mark to write: its row, and whether it takes a free row.
pub(super) type MarkPlan = Option<(usize, bool)>;

fn full(need: u32) -> EmitError {
    EmitError::Capacity(CapacityExceeded {
        what: Capacity::Record,
        need,
        free: 0,
    })
}

mod sweep;
pub(super) use sweep::Sweep;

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

    /// Journals free word `word` of table `t` in region `reg`. The targets
    /// are numbered per region (`LKI_FREE` and `PENDING_FREE` are both 1),
    /// so the region picks the table first, as [`restore`] does.
    fn free_word(&mut self, reg: u8, t: u16, word: usize, ev: u16) -> Result<(), EmitError> {
        let w = match (reg, t) {
            (region::LKI, _) => self.lki_free.get(word),
            (_, target::PENDING_FREE) => self.pending_free.get(word),
            (_, target::DELAYED_FREE) => self.delayed_free.get(word),
            _ => self.trig_free.get(word),
        };
        let w = *w.ok_or(EmitError::Capacity(CapacityExceeded {
            what: Capacity::Record,
            need: 1,
            free: 0,
        }))?;
        self.save_row(reg, t, 4 * word, &w.to_le_bytes(), ev)
    }

    /// Sets free bit `i` of table `t` in region `reg` (see [`Self::free_word`]).
    fn set_bit(&mut self, reg: u8, t: u16, i: usize, free: bool) {
        let words = match (reg, t) {
            (region::LKI, _) => &mut *self.lki_free,
            (_, target::PENDING_FREE) => &mut *self.pending_free,
            (_, target::DELAYED_FREE) => &mut *self.delayed_free,
            _ => &mut *self.trig_free,
        };
        if let Some(w) = words.get_mut(i / 32) {
            if free {
                *w |= 1 << (i % 32);
            } else {
                *w &= !(1 << (i % 32));
            }
        }
    }

    // Every fold here journals all it will write before its first write,
    // so a stall on the undo mark leaves the store as it was (all or
    // nothing, REVIEW-main F4): each helper comes as a `*_save` that only
    // journals and a `*_put` that only writes.

    /// The row LKI image `img` goes to, and whether it is a free row: a
    /// live row holding the same image takes one more holder (D17: holders
    /// of one departed object share its record), else the lowest free row
    /// other than `skip`.
    fn lki_find(&self, img: &[u8; Lki::SIZE], skip: Option<usize>) -> Option<(usize, bool)> {
        let rows = self.lki.len();
        let want = lki_from_bytes(img);
        // The old reference first: one compare rejects almost every row
        // before the whole record is compared.
        let shared = (0..rows).find(|&i| {
            self.lki.get(i).is_some_and(|l| {
                l.old == want.old && !is_free(self.lki_free, i) && {
                    let mut w = want;
                    w.refs = l.refs;
                    l.refs < u8::MAX - 1 && *l == w
                }
            })
        });
        if let Some(i) = shared {
            return Some((i, false));
        }
        lowest_free_but(self.lki_free, rows, skip).map(|i| (i, true))
    }

    /// Journals LKI row `row`, and for a free row its free word, before
    /// [`Self::lki_hold`].
    fn lki_save(&mut self, row: usize, fresh: bool, ev: u16) -> Result<(), EmitError> {
        let prior = self.lki.get(row).map(lki_to_bytes).ok_or(full(1))?;
        self.save_row(region::LKI, target::LKI, Lki::SIZE * row, &prior, ev)?;
        if fresh {
            self.free_word(region::LKI, target::LKI_FREE, row / 32, ev)?;
        }
        Ok(())
    }

    /// Adds `refs` holders to row `row`: a free row takes image `b`.
    fn lki_hold(&mut self, row: usize, fresh: bool, b: &[u8; Lki::SIZE], refs: u8) {
        if !fresh {
            if let Some(x) = self.lki.get_mut(row) {
                x.refs = x.refs.saturating_add(refs);
            }
            return;
        }
        let mut rec = lki_from_bytes(b);
        rec.refs = refs;
        self.set_bit(region::LKI, target::LKI_FREE, row, false);
        if let Some(x) = self.lki.get_mut(row) {
            *x = rec;
        }
    }

    /// Journals what [`Self::lki_release_put`] writes for row `row`.
    fn lki_release_save(&mut self, row: u16, n: u8, ev: u16) -> Result<(), EmitError> {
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
        if prior.refs <= n {
            self.free_word(region::LKI, target::LKI_FREE, k / 32, ev)?;
        }
        Ok(())
    }

    /// Drops `n` holders of LKI row `row`; the last frees it (D17).
    fn lki_release_put(&mut self, row: u16, n: u8) {
        let k = row as usize;
        if row == NO_LKI || is_free(self.lki_free, k) {
            return;
        }
        let Some(prior) = self.lki.get(k).copied() else {
            return;
        };
        if prior.refs <= n {
            self.set_bit(region::LKI, target::LKI_FREE, k, true);
            if let Some(x) = self.lki.get_mut(k) {
                *x = Lki::ZERO;
            }
        } else if let Some(x) = self.lki.get_mut(k) {
            x.refs -= n;
        }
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

    /// Journals a state trigger's on-the-stack mark (CR 603.8) before
    /// [`Self::mark_put`]: the row it writes, and whether it flips the row's
    /// free bit: it takes a free row to set `on_stack`, and frees the row
    /// when clearing `on_stack` leaves it holding nothing (no `last_turn`;
    /// 08 "Lifetimes", REVIEW-main F20). `None` writes nothing.
    pub(super) fn mark_save(
        &mut self,
        source: u32,
        ability: u16,
        on: bool,
        ev: u16,
    ) -> Result<MarkPlan, EmitError> {
        let (row, take) = match self.mark_of(source, ability) {
            Some(r) => (r, false),
            None if !on => return Ok(None),
            None => (
                lowest_free(self.trig_free, self.trig_records.len()).ok_or(full(1))?,
                true,
            ),
        };
        let prior = self.trig_records.get(row).copied().ok_or(full(1))?;
        let take = take || (!on && prior.last_turn() == 0);
        if take {
            self.free_word(region::PENDING, target::MARKS_FREE, row / 32, ev)?;
        }
        self.save_row(
            region::PENDING,
            target::MARKS,
            TrigMark::SIZE * row,
            &mark_to_bytes(&prior),
            ev,
        )?;
        Ok(Some((row, take)))
    }

    /// Writes the mark [`Self::mark_save`] planned.
    pub(super) fn mark_put(&mut self, plan: MarkPlan, source: u32, ability: u16, on: bool) {
        let Some((row, take)) = plan else {
            return;
        };
        if take {
            self.set_bit(region::PENDING, target::MARKS_FREE, row, !on);
        }
        if take && !on {
            if let Some(m) = self.trig_records.get_mut(row) {
                *m = TrigMark::ZERO;
            }
            return;
        }
        if let Some(m) = self.trig_records.get_mut(row) {
            if on && m.source != source {
                *m = TrigMark::ZERO;
            }
            m.source = source;
            m.ability = ability;
            m.set_on_stack(u8::from(on));
        }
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
        let both = ev.cause & pend::SOURCE_IS_SUBJECT != 0;
        let mut next = RECORD_WORDS;
        let subject = if ev.cause & pend::SUBJECT_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            next += LKI_WORDS;
            Some(words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?)
        } else {
            None
        };
        let source = if ev.cause & pend::SOURCE_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            Some(words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?)
        } else {
            None
        };
        let source = if both { subject } else { source };
        let need_lki = u32::from(subject.is_some()) + u32::from(source.is_some());
        let sub_plan = match &subject {
            Some(img) => Some(self.lki_find(img, None).ok_or(full(need_lki))?),
            None => None,
        };
        let src_plan = match &source {
            Some(img) if subject.as_ref().is_some_and(|s| same_lki(s, img)) => sub_plan,
            Some(img) => {
                let skip = sub_plan.and_then(|(r, fresh)| fresh.then_some(r));
                Some(self.lki_find(img, skip).ok_or(full(need_lki))?)
            }
            None => None,
        };
        let one_row = sub_plan.is_some() && sub_plan.map(|p| p.0) == src_plan.map(|p| p.0);
        // Journal everything first.
        if let Some((r, fresh)) = sub_plan {
            self.lki_save(r, fresh, ev.batch)?;
        }
        if let (Some((r, fresh)), false) = (src_plan, one_row) {
            self.lki_save(r, fresh, ev.batch)?;
        }
        let prior = self.pending.get(row).map(pending_to_bytes).ok_or(full(1))?;
        self.save_row(
            region::PENDING,
            target::PENDING,
            Pending::SIZE * row,
            &prior,
            ev.batch,
        )?;
        self.free_word(region::PENDING, target::PENDING_FREE, row / 32, ev.batch)?;
        let state = p.flags & pflag::STATE != 0;
        let mark = if state {
            self.mark_save(p.source, p.ability, true, ev.batch)?
        } else {
            None
        };
        // Then write.
        p.subject_lki = NO_LKI;
        p.source_lki = NO_LKI;
        if let (Some((r, fresh)), Some(img)) = (sub_plan, subject.as_ref()) {
            self.lki_hold(r, fresh, img, 1 + u8::from(one_row));
            p.subject_lki = r as u16;
        }
        if let (Some((r, fresh)), Some(img)) = (src_plan, source.as_ref()) {
            if !one_row {
                self.lki_hold(r, fresh, img, 1);
            }
            p.source_lki = r as u16;
        }
        self.set_bit(region::PENDING, target::PENDING_FREE, row, false);
        self.mark_put(mark, p.source, p.ability, true);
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
        self.free_word(region::PENDING, target::PENDING_FREE, row / 32, ev.batch)?;
        // Each LKI field holds one reference, the same row twice included.
        let two = p.source_lki != p.subject_lki;
        let n = if two { 1 } else { 2 };
        self.lki_release_save(p.subject_lki, n, ev.batch)?;
        if two {
            self.lki_release_save(p.source_lki, 1, ev.batch)?;
        }
        let drop = p.flags & pflag::STATE != 0 && ev.cause == put::DROP;
        let mark = if drop {
            self.mark_save(p.source, p.ability, false, ev.batch)?
        } else {
            None
        };
        self.lki_release_put(p.subject_lki, n);
        if two {
            self.lki_release_put(p.source_lki, 1);
        }
        self.mark_put(mark, p.source, p.ability, false);
        self.set_bit(region::PENDING, target::PENDING_FREE, row, true);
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
        // The record holds one reference to the LKI row it names, which
        // `DelayedEnd` releases (D17, REVIEW-main F4): a live row with room.
        let named = match rec.named_lki {
            NO_LKI => None,
            r => {
                let k = r as usize;
                let held = self
                    .lki
                    .get(k)
                    .copied()
                    .filter(|_| !is_free(self.lki_free, k));
                let l = held.ok_or(bad)?;
                if l.refs >= u8::MAX - 1 {
                    return Err(full(1));
                }
                Some((k, l))
            }
        };
        self.save_row(
            region::PENDING,
            target::DELAYED,
            Delayed::SIZE * row,
            &prior,
            ev.batch,
        )?;
        self.free_word(region::PENDING, target::DELAYED_FREE, row / 32, ev.batch)?;
        if let Some((k, l)) = named {
            self.save_row(
                region::LKI,
                target::LKI,
                Lki::SIZE * k,
                &lki_to_bytes(&l),
                ev.batch,
            )?;
        }
        if let Some(x) = named.and_then(|(k, _)| self.lki.get_mut(k)) {
            x.refs += 1;
        }
        self.set_bit(region::PENDING, target::DELAYED_FREE, row, false);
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
        self.free_word(region::PENDING, target::DELAYED_FREE, row / 32, ev.batch)?;
        self.lki_release_save(rec.named_lki, 1, ev.batch)?;
        self.lki_release_put(rec.named_lki, 1);
        self.set_bit(region::PENDING, target::DELAYED_FREE, row, true);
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
