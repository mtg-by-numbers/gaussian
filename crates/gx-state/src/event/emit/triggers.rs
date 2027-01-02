//! `TriggerPend`, `TriggerPut`, `DelayedAdd` and `DelayedEnd` folds: the
//! pending area, trigger records, delayed records and the LKI rows pending
//! triggers hold (08 "Data", "Lifetimes"; D1, D17).
//!
//! Row encodings:
//! - `TriggerPend`: `a` is the payload offset of the staged pending record,
//!   12 u16 words holding its 24 spec bytes little-endian. `cause` bit
//!   [`pend::SUBJECT_LKI`] says a 36-word LKI image (72 spec bytes) of the
//!   event's subject follows, and [`pend::SOURCE_LKI`] says one of the
//!   source follows it (or, with [`pend::SOURCE_IS_SUBJECT`], that the
//!   subject's row serves both). `b` is what the source was attacking as it left, plus 1,
//!   when the ability reads it (CR 608.2h), else 0. `c` is how many words of kept counters end the
//!   payload (`spill::kept`; CR 122.2, 603.10a), 0 for none. The fold takes the lowest free pending row
//!   (08 "Lifetimes"), the lowest free LKI rows, and for a state trigger
//!   (`flags` [`pflag::STATE`]) a trigger record with `on_stack` set (CR 603.8).
//! - `TriggerPut`: `c` is the pending row, `cause` [`put::PUT`] or
//!   [`put::DROP`] (CR 603.3, 603.3d). The row is zeroed and freed and its
//!   LKI references released; a dropped state trigger clears `on_stack`.
//! - `DelayedAdd`: `a` is the payload offset of the staged 12-word delayed
//!   record; the lowest free delayed row takes it (CR 603.7).
//!   With `cause` bit [`delayed_add::SOURCE`] no record is made: the record in row `c` takes the
//!   staged image as the last-known row of its source (CR 603.7d, 608.2h).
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
    /// A 36-word LKI image of the subject follows the record.
    pub const SUBJECT_LKI: u8 = 1;
    /// A 36-word LKI image of the source follows (after the subject's).
    pub const SOURCE_LKI: u8 = 2;
    /// The source is the subject: its LKI row serves both.
    pub const SOURCE_IS_SUBJECT: u8 = 4;
    /// An event group follows (`[count: u16, members...]`, CR 603.2c).
    pub const GROUP: u8 = 8;
    /// Each group member is followed by its 36-word LKI image (CR 603.10a).
    pub const GROUP_LKI: u8 = 16;
    /// The subject's image is followed by its facts word, 4 u16 words
    /// (D-ARCH1): set only when that word is nonzero.
    pub const SUBJECT_FACTS: u8 = 32;
    /// The source's image is followed by its facts word (D-ARCH1).
    pub const SOURCE_FACTS: u8 = 64;
    /// With [`GROUP_LKI`], each member image is followed by its facts word
    /// (D-ARCH1), zero allowed.
    pub const GROUP_FACTS: u8 = 128;
}

/// `DelayedAdd.cause` bits.
pub mod delayed_add {
    /// No new record: delayed record `c` takes the 36-word LKI image that is staged as its
    /// source's, as the source leaves (CR 603.7d, 608.2h).
    pub const SOURCE: u8 = 1;
    /// The image is followed by its facts word, 4 u16 words (D-ARCH1).
    pub const FACTS: u8 = 2;
}

/// `PendingLki.cause` bits.
pub mod pending_lki {
    /// The image is followed by its facts word, 4 u16 words (D-ARCH1).
    pub const FACTS: u8 = 1;
    /// An ability of the source that waits reads what it is attacking: the row keeps it
    /// (CR 608.2h; `spill::attacking`).
    pub const ATTACKED: u8 = 2;
    /// Some ability of the game asks what blocked its source: the row keeps what blocked this one
    /// (CR 608.2h; `spill::attached`).
    pub const FOUGHT: u8 = 4;
    /// Some ability of the game counts stickers: the row keeps those of this object (CR 123.4, 608.2h).
    pub const STICKERS: u8 = 8;
}

/// `TriggerPut.cause` values.
pub mod put;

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
    /// A triggered ability compiled from card text: `ability` is its effect
    /// routine (08 "Compiled triggered abilities").
    pub const PROGRAM: u8 = 16;
    /// Each member of `group_at` holds one LKI reference (CR 603.10a, D17).
    pub const GROUP_LKI: u8 = 32;
    /// "This ability triggers only once each turn" (CR 603.2h): the fold
    /// stamps the trigger record's `last_turn`; `gx-core::trigger` reads it.
    pub const ONCE_EACH_TURN: u8 = 64;
    /// An "until" return (CR 610.3, 610.4): a one-shot effect done at once
    /// after the event, never waiting on the stack for priority.
    pub const ONE_SHOT: u8 = 128;
}

/// "No LKI row" in a pending or delayed record (08-pending.toml).
pub const NO_LKI: u16 = 0xFFFF;

/// u16 words of a staged pending or delayed record.
pub const RECORD_WORDS: usize = 12;
/// u16 words of a staged LKI image: the whole `lki.toml` record.
pub const LKI_WORDS: usize = Lki::SIZE / 2;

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
    /// LKI rows, under [`region::LKI`](crate::journal::region::LKI) (offset = row x 72).
    pub const LKI: u16 = 0;
    /// LKI free words, under `region::LKI`.
    pub const LKI_FREE: u16 = 1;
    /// LKI spill entries (everything but their `next`, see
    /// [`crate::event::emit::triggers::lki`]) at `16 x id`, and the pool
    /// header's 8 bytes at offset 0, under `region::LKI` (D-ARCH1).
    pub const LKI_SPILL: u16 = 2;
    /// The `refs` byte of one LKI row, under `region::LKI` (offset =
    /// `row x 64 + REFS_AT`): a hold or a release that leaves holders changes
    /// nothing else in the row, so it journals only this byte (#391, D17).
    pub const LKI_REFS: u16 = 3;
}

/// The byte of a row that holds `refs`, which [`lki_to_bytes`] writes at the
/// same position: `old` 4 B, `new_ref` 4 B, `from`, `to`, `bits_owner`, then
/// `refs`.
pub(super) const REFS_AT: usize = core::mem::offset_of!(Lki, refs);

#[cfg(test)]
#[path = "triggers/refs_tests.rs"]
mod refs_tests;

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
    w.put(&p.group_at.to_le_bytes());
    w.put(&p.reserve.to_le_bytes());
    b
}

/// A pending record from its 24 spec bytes.
#[inline(always)] // As a call it cost 1,944 instructions a step of `trigger_wipe`.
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
        group_at: r.u16(),
        reserve: r.u16(),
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
    w.put(&[
        p.kind,
        p.qualifier,
        p.controller,
        p.flags,
        p.player,
        p.reserve,
    ]);
    w.put(&p.number.to_le_bytes());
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
        player: r.u8(),
        reserve: r.u8(),
        number: r.u16(),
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

/// An LKI record as its 72 spec bytes.
pub fn lki_to_bytes(l: &Lki) -> [u8; Lki::SIZE] {
    let mut b = [0u8; Lki::SIZE];
    let mut w = W { b: &mut b, at: 0 };
    w.put(&l.old.to_le_bytes());
    w.put(&l.new_ref.to_le_bytes());
    w.put(&[l.from, l.to, l.bits_owner, l.refs]);
    w.put(&l.attached.to_le_bytes());
    w.put(&l.chars_copy);
    b
}

/// An LKI record from its 72 spec bytes.
#[inline(always)] // As a call it cost 4,464 instructions a step of `trigger_wipe`.
pub fn lki_from_bytes(b: &[u8]) -> Lki {
    let mut r = R { b, at: 0 };
    Lki {
        old: r.u32(),
        new_ref: r.u32(),
        from: r.u8(),
        to: r.u8(),
        bits_owner: r.u8(),
        refs: r.u8(),
        attached: r.u32(),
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

pub(super) fn words_to_bytes<const K: usize>(w: &[u16]) -> Option<[u8; K]> {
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

/// The used rows below `rows`, ascending: one step per used row, read from
/// the free words a word at a time, as `derive::members` reads a set.
fn used_rows(words: &[u32], rows: usize) -> impl Iterator<Item = usize> + '_ {
    words
        .iter()
        .enumerate()
        .flat_map(|(w, &x)| {
            let mut m = !x;
            core::iter::from_fn(move || {
                if m == 0 {
                    return None;
                }
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                Some(32 * w + i)
            })
        })
        .take_while(move |&i| i < rows)
}

/// The `old` reference of an LKI image: its first four bytes (`lki.toml`).
pub(super) fn image_old(img: &[u8; Lki::SIZE]) -> u32 {
    img.first_chunk::<4>().map_or(0, |b| u32::from_le_bytes(*b))
}

/// Two LKI images of one departure: equal in every field but `refs` and the
/// spill-pool id the row's copied entry names (D-ARCH1: not part of the
/// object).
fn same_lki(a: &[u8; Lki::SIZE], b: &[u8; Lki::SIZE]) -> bool {
    image_eq(&lki_from_bytes(a), &lki_from_bytes(b))
}

/// Whether `a` and `b` are one image: every field but `refs` and the copied
/// entry's two pool links — its `spill` id and its `granted` count — which are
/// allocator state, not the object (D-ARCH1; a row never points into
/// `derived`, so its copy claims no granted chain).
fn image_eq(a: &Lki, b: &Lki) -> bool {
    const SPILL: usize = core::mem::offset_of!(crate::store::d06_layers::ChEntry, spill);
    const GRANTED: usize = core::mem::offset_of!(crate::store::d06_layers::ChEntry, granted);
    const _: () =
        assert!(SPILL + 2 <= GRANTED && GRANTED < crate::store::d06_layers::ChEntry::SIZE);
    // Field by field, the three runs of the copied entry around the two
    // excluded cells compared in place: no 72-byte copy of either record.
    let (x, y) = (&a.chars_copy, &b.chars_copy);
    a.old == b.old
        && a.new_ref == b.new_ref
        && a.from == b.from
        && a.to == b.to
        && a.bits_owner == b.bits_owner
        && a.attached == b.attached
        && x.get(..SPILL) == y.get(..SPILL)
        && x.get(SPILL + 2..GRANTED) == y.get(SPILL + 2..GRANTED)
        && x.get(GRANTED + 1..) == y.get(GRANTED + 1..)
}

/// The facts word `mask`'s four words hold at `*next`, which advances past
/// them; `None` when the payload's cause does not set `mask` (a payload
/// without the words reads as today).
fn facts_at(
    ev: &Event,
    words: &[u16],
    next: &mut usize,
    mask: u8,
) -> Result<Option<u64>, EmitError> {
    if ev.cause & mask == 0 {
        return Ok(None);
    }
    let w = words
        .get(*next..)
        .ok_or(EmitError::BadOperand(K::TriggerPend))?;
    *next += crate::facts::WORDS;
    crate::facts::from_words(w)
        .map(Some)
        .ok_or(EmitError::BadOperand(K::TriggerPend))
}

/// The lowest free row below `rows`: a word at a time, by trailing zeros
/// (08 "Placement"); a row past the words reads as free, as [`is_free`].
pub fn lowest_free(words: &[u32], rows: usize) -> Option<usize> {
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

pub(super) mod full;
use full::{delayed_full, hold_full, lki_full, pend_full, trig_full, word_full};

mod bytes;
mod group;
mod group_lki;
mod lki;
mod restore;
mod set_lki;
mod source_lki;
mod spill;
mod sweep;
mod turn;
use bytes::{R, W};
pub(in crate::event::emit) use group::GROUP_AT;
pub(in crate::event::emit) use group::LkiDeltas;
pub use group::{
    GROUP_GIVER_BIT, GROUP_LKI_BIT, GROUP_NAMED_BIT, GROUP_OTHER_BIT, GROUP_TAG, GROUP_TAG_MASK,
    MAX_TAG_WORDS, MODE_TAG, TAG_BITS, ability_giver, ability_group, ability_group_is_named,
    ability_group_whole, ability_group_word_offset, ability_other, ability_tag_run,
    ability_tag_word, decode_group, encode_group, lone_choice_at, lone_group_word, members_of,
};
pub use group_lki::group_lki_cause;
pub use lki::{image_renewed, phased_image};
pub(super) use restore::restore;
pub use source_lki::{HOST_ROW, ability_host_row, ability_source_host, source_lki_cause};
pub use spill::{
    AbilityImage, FIGHTS, KeptCells, MAX_ATTACHED, MAX_BLOCKING, MAX_SPELL_WORDS, SpellImage,
    attacked_kept_unread, chain_head, combat_attacked, combat_blocked_by, lki_awaits,
    lki_row_ability, lki_row_attached, lki_row_attacked, lki_row_attacked_retarget,
    lki_row_blocked_by, lki_row_blocking, lki_row_cells, lki_row_counter, lki_row_facts,
    lki_row_objects_retarget, lki_row_spell, lki_row_spell_retarget, lki_row_stickers,
};
pub(in crate::event::emit) use spill::{Spills, kept_row, kept_tail};
pub(super) use sweep::Sweep;

// ---------------------------------------------------------------- folds

impl<B: MarkOps> Regions<'_, B> {
    fn save_row<const REG: u8, const N: usize>(
        &mut self,
        t: u16,
        off: usize,
        b: &[u8; N],
        ev: u16,
    ) -> Result<(), EmitError> {
        if self.mb.is_open() {
            self.save_image::<REG, N>(t, off, b, ev)?;
        }
        Ok(())
    }

    /// Journals free word `word` of table `t` in region `reg`. The targets
    /// are numbered per region (`LKI_FREE` and `PENDING_FREE` are both 1),
    /// so the region picks the table first, as [`restore`] does.
    fn free_word<const REG: u8>(&mut self, t: u16, word: usize, ev: u16) -> Result<(), EmitError> {
        let w = match (REG, t) {
            (region::LKI, _) => self.lki_free.get(word),
            (_, target::PENDING_FREE) => self.pending_free.get(word),
            (_, target::DELAYED_FREE) => self.delayed_free.get(word),
            _ => self.trig_free.get(word),
        };
        let w = *w.ok_or(word_full())?;
        self.save_row::<REG, _>(t, 4 * word, &w.to_le_bytes(), ev)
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
    // nothing): each helper comes as a `*_save` that only
    // journals and a `*_put` that only writes.

    /// The row LKI image `img` goes to, and whether it is a free row: a
    /// live row holding the same image takes one more holder (D17: holders
    /// of one departed object share its record), else the lowest free row
    /// other than `skip`.
    fn lki_find(&self, img: &[u8; Lki::SIZE], skip: Option<usize>) -> Option<(usize, bool)> {
        let rows = self.lki.len();
        // The old reference first (its four bytes, read without decoding the
        // image): one compare rejects almost every row before the whole
        // record is compared. A plain walk of the words, not `used_rows`: whether the calls
        // of that iterator are inlined moved `trigger_wipe` by 3%.
        let old = image_old(img);
        for (w, &free) in self.lki_free.iter().enumerate() {
            let mut used = !free;
            while used != 0 {
                let i = 32 * w + used.trailing_zeros() as usize;
                used &= used - 1;
                // The bits past the last row name none.
                let Some(l) = self.lki.get(i) else {
                    break;
                };
                if l.old == old && l.refs < u8::MAX - 1 && image_eq(l, &lki_from_bytes(img)) {
                    return Some((i, false));
                }
            }
        }
        lowest_free_but(self.lki_free, rows, skip).map(|i| (i, true))
    }

    /// Whether another pending state-trigger row or ability object on the
    /// stack holds the state trigger (`source`, `ability`), apart from the
    /// row `skip_row` and stack slot `skip_slot` that are leaving (CR 603.8,
    /// 603.2d): the additional copies pended together are each on the stack.
    /// A copy of the ability (CR 707.10) is not the ability that triggered
    /// and does not hold the state trigger.
    pub(super) fn state_elsewhere(
        &self,
        source: u32,
        ability: u16,
        skip_row: Option<usize>,
        skip_slot: Option<usize>,
    ) -> bool {
        if self.mark_of(source, ability).is_none() {
            return false;
        }
        let pending = used_rows(self.pending_free, self.pending.len()).any(|i| {
            Some(i) != skip_row
                && self.pending.get(i).is_some_and(|p| {
                    p.source == source && p.ability == ability && p.flags & pflag::STATE != 0
                })
        });
        pending
            || self.slots.iter().enumerate().any(|(i, s)| {
                Some(i) != skip_slot
                    && s.zone == zone::stack(self.n)
                    && s.stack_source == source
                    && s.stack_ability == ability
                    && s.cast_flags & crate::event::push_ability::ACTIVATED == 0
                    && s.status & status::COPY == 0
            })
    }

    /// The trigger record of (`source`, `ability`), if any.
    fn mark_of(&self, source: u32, ability: u16) -> Option<usize> {
        used_rows(self.trig_free, self.trig_records.len()).find(|&i| {
            self.trig_records
                .get(i)
                .is_some_and(|m| m.source == source && m.ability == ability)
        })
    }

    /// Journals a state trigger's on-the-stack mark (CR 603.8) before
    /// [`Self::mark_put`]: the row it writes, and whether it flips the row's
    /// free bit: it takes a free row to set `on_stack`, and frees the row
    /// when clearing `on_stack` leaves it holding nothing (no `last_turn`;
    /// 08 "Lifetimes"). `None` writes nothing.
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
                lowest_free(self.trig_free, self.trig_records.len()).ok_or(trig_full())?,
                true,
            ),
        };
        let prior = self.trig_records.get(row).copied().ok_or(trig_full())?;
        let take = take || (!on && prior.last_turn() == 0);
        if on {
            self.mark_src_save(source, ev)?;
        }
        if take {
            self.free_word::<{ region::PENDING }>(target::MARKS_FREE, row / 32, ev)?;
        }
        self.save_row::<{ region::PENDING }, _>(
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
        if on {
            self.mark_src_put(source);
        }
    }

    /// Journals pending row `row` and its free bit, which a `TriggerPend` writes. In line, as the
    /// row is an image of its own for every trigger.
    #[inline(always)]
    fn pending_save(&mut self, row: usize, batch: u16) -> Result<(), EmitError> {
        let prior = self
            .pending
            .get(row)
            .map(pending_to_bytes)
            .ok_or(pend_full())?;
        let off = Pending::SIZE * row;
        self.save_row::<{ region::PENDING }, _>(target::PENDING, off, &prior, batch)?;
        self.free_word::<{ region::PENDING }>(target::PENDING_FREE, row / 32, batch)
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
        let row = lowest_free(self.pending_free, self.pending.len()).ok_or(pend_full())?;
        if ev.cause & pend::GROUP != 0 {
            return self.fold_trigger_pend_group(ev, words, p, row);
        }
        if ev.cause & pend::GROUP_LKI != 0 {
            return Err(bad);
        }
        p.group_at = 0;
        p.flags &= !pflag::GROUP_LKI;
        let both = ev.cause & pend::SOURCE_IS_SUBJECT != 0;
        let mut next = RECORD_WORDS;
        let (subject, sub_facts) = if ev.cause & pend::SUBJECT_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            next += LKI_WORDS;
            let w = Some(words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?);
            (w, facts_at(ev, words, &mut next, pend::SUBJECT_FACTS)?)
        } else {
            (None, None)
        };
        let (source, src_facts) = if ev.cause & pend::SOURCE_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            next += LKI_WORDS;
            let w = Some(words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?);
            (w, facts_at(ev, words, &mut next, pend::SOURCE_FACTS)?)
        } else {
            (None, None)
        };
        let tail = kept_tail(ev, words, next)?;
        let source = if both { subject } else { source };
        let need_lki = u32::from(subject.is_some()) + u32::from(source.is_some());
        let sub_plan = match &subject {
            Some(img) => Some(self.lki_find(img, None).ok_or(lki_full(need_lki))?),
            None => None,
        };
        let src_plan = match &source {
            Some(img) if subject.as_ref().is_some_and(|s| same_lki(s, img)) => sub_plan,
            Some(img) => {
                let skip = sub_plan.and_then(|(r, fresh)| fresh.then_some(r));
                Some(self.lki_find(img, skip).ok_or(lki_full(need_lki))?)
            }
            None => None,
        };
        let one_row = sub_plan.is_some() && sub_plan.map(|p| p.0) == src_plan.map(|p| p.0);
        // The facts words a fresh row takes (D-ARCH1): one spill entry each.
        let mut spills = Spills::EMPTY;
        self.spills_save(&mut spills, sub_plan, sub_facts, ev.batch)?;
        if !one_row {
            self.spills_save(&mut spills, src_plan, src_facts, ev.batch)?;
        }
        let kept = || {
            kept_row(sub_plan, (&subject, sub_facts), true)
                .into_iter()
                .chain(kept_row(src_plan, (&source, src_facts), !one_row))
        };
        self.kept_save(&mut spills, tail, kept, ev.batch)?;
        // Journal everything first.
        if let Some(plan) = src_plan {
            self.attacked_save(plan, ev.b, ev.batch)?;
        }
        self.pend_patch_holds_save(
            (sub_plan, subject.as_ref()),
            (src_plan, source.as_ref()),
            one_row,
            ev.batch,
        )?;
        if let Some((r, fresh)) = sub_plan {
            self.lki_save(r, fresh, ev.batch)?;
        }
        if let (Some((r, fresh)), false) = (src_plan, one_row) {
            self.lki_save(r, fresh, ev.batch)?;
        }
        self.pending_save(row, ev.batch)?;
        let (mark, turn) = self.record_marks(&p, ev.batch)?;
        // Then write.
        p.subject_lki = NO_LKI;
        p.source_lki = NO_LKI;
        if let (Some((r, fresh)), Some(img)) = (sub_plan, subject.as_ref()) {
            self.lki_hold(r, fresh, img, 1 + u8::from(one_row), sub_facts, &mut spills);
            p.subject_lki = r as u16;
        }
        if let (Some((r, fresh)), Some(img)) = (src_plan, source.as_ref()) {
            if !one_row {
                self.lki_hold(r, fresh, img, 1, src_facts, &mut spills);
            }
            self.attacked_put(r, ev.b);
            p.source_lki = r as u16;
        }
        self.kept_put(&mut spills, tail, kept);
        self.set_bit(region::PENDING, target::PENDING_FREE, row, false);
        self.mark_put(mark, p.source, p.ability, true);
        self.mark_turn_put(turn, p.source, p.ability);
        if let Some(x) = self.pending.get_mut(row) {
            *x = p;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `DelayedAdd` (CR 603.7).
    pub(super) fn fold_delayed_add(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        if ev.cause & delayed_add::SOURCE != 0 {
            return self.fold_delayed_source(ev, payload);
        }
        let bad = EmitError::BadOperand(K::DelayedAdd);
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let b = words_to_bytes::<{ Delayed::SIZE }>(words).ok_or(bad)?;
        let rec = delayed_from_bytes(&b);
        let row = lowest_free(self.delayed_free, self.delayed.len()).ok_or(delayed_full())?;
        let prior = self
            .delayed
            .get(row)
            .map(delayed_to_bytes)
            .ok_or(delayed_full())?;
        // The record holds one reference to the LKI row it names, which
        // `DelayedEnd` releases (D17): a live row with room.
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
                    return Err(lki_full(1));
                }
                Some((k, l))
            }
        };
        self.save_row::<{ region::PENDING }, _>(
            target::DELAYED,
            Delayed::SIZE * row,
            &prior,
            ev.batch,
        )?;
        self.free_word::<{ region::PENDING }>(target::DELAYED_FREE, row / 32, ev.batch)?;
        if let Some((k, l)) = named {
            self.save_row::<{ region::LKI }, _>(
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
        self.save_row::<{ region::PENDING }, _>(
            target::DELAYED,
            Delayed::SIZE * row,
            &delayed_to_bytes(&rec),
            ev.batch,
        )?;
        self.free_word::<{ region::PENDING }>(target::DELAYED_FREE, row / 32, ev.batch)?;
        self.patch_drop_save(
            self.lki_patch_drop(rec.named_lki, 1),
            K::DelayedEnd,
            ev.batch,
        )?;
        self.lki_release_save(rec.named_lki, 1, ev.batch)?;
        self.lki_release_put(rec.named_lki, 1);
        self.set_bit(region::PENDING, target::DELAYED_FREE, row, true);
        if let Some(x) = self.delayed.get_mut(row) {
            *x = Delayed::ZERO;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}
