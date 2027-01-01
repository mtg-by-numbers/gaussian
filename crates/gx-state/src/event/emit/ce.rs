//! `CeAdd` and `CeEnd` folds: continuous effects from resolution as store
//! `CeRecord`s (06 "Data", CR 611.2; D1).
//!
//! Row encodings:
//! - `CeAdd`: `c` is the record index, which must be free; `a` is the
//!   payload offset of the staged record, 14 u16 words holding its 28 spec
//!   bytes little-endian. When the record's scope names a locked set
//!   ([`scope`]), the set's S/32 u32 words follow as 2 x S/32 u16 words
//!   (low half first) and the set must be free. The fold stamps the record
//!   with the header's next timestamp (CR 613.7b) and keeps the staged
//!   stamp only when [`flag::KEEP_TS`] is set (a rollback keep, or 613.7n).
//! - `CeEnd`: `c` is the record index, which must be in use; the record is
//!   zeroed and freed, and so is its locked set (CR 611.2b).
//!
//! Journal: the record bytes and the two free-mask words go to
//! [`region::CE`]; the locked words to [`pool::LOCKED`]. [`restore`] is
//! rollback's side. Nothing panics and nothing allocates.

use super::*;
use crate::store::d06_layers::CeRecord;

/// Journal target of a `ce_free` word in [`region::CE`] (record indices are lower).
pub const CE_FREE_TARGET: u16 = 0xFFFF;
/// Journal target of a `locked_free` word in [`region::CE`].
pub const LOCKED_FREE_TARGET: u16 = 0xFFFE;

/// `CeRecord.scope` encoding (06 "Data": "ObjRef or set id").
pub mod scope {
    /// No scope: the effect's filter decides its members each walk (611.3a style).
    pub const NONE: u32 = 0;
    /// The first locked-set scope: `SET + k` names locked set `k` (0 to 15).
    /// An incarnation-0 value never resolves as an ObjRef, so the two never meet.
    pub const SET: u32 = 1;
    /// Locked sets in the store.
    pub const SETS: u32 = 16;
    /// The locked set a scope names, if any.
    pub const fn set(scope: u32) -> Option<usize> {
        if scope >= SET && scope < SET + SETS {
            Some((scope - SET) as usize)
        } else {
            None
        }
    }
}

/// `CeRecord` flag bits (06-ce-record.toml `flags`, 4 bits).
pub mod flag {
    /// Its scope is fixed at resolution (CR 611.2c).
    pub const LOCKED: u8 = 1;
    /// A rules-only effect (613.11).
    pub const RULES: u8 = 2;
    /// A player effect (613.10).
    pub const PLAYER: u8 = 4;
    /// A copy effect (layer 1a, 707.2; 06-ce-record.toml `flags` bit 3).
    pub const COPY: u8 = 8;
}

/// `CeAdd` row flag (events.toml `CeAdd` payload `flags`): keep the staged
/// `ts` instead of stamping (a keep re-emit).
pub const ADD_KEEP_TS: u8 = 1;

/// `CeAdd` row flag: the row indexes no staged words, it is the record itself ([`made_record`]).
pub const ADD_MADE: u8 = 2;

/// The bit of an [`ADD_MADE`] row's `b`, above the layer: its effect lasts until end of turn (CR 514.2).
pub const MADE_THIS_TURN: u32 = 1 << 31;

/// The record of the [`ADD_MADE`] row `ev`: the parts from `b` (the routine, the part, the layer) on the
/// object `a`, for as long as that is on the battlefield, controlled by the row's seat (CR 611.2, 614.1c);
/// [`MADE_THIS_TURN`] in `b` ends it with the turn.
pub fn made_record(ev: &Event) -> CeRecord {
    let mut rec = CeRecord {
        src: ev.a,
        until: ev.a,
        scope: ev.a,
        routine: ev.b as u16,
        part: (ev.b >> 16) as u8,
        layer: (ev.b >> 24) as u8 & 0x7F,
        dur_kind: if ev.b & MADE_THIS_TURN == 0 {
            dur::WHILE_ON_BATTLEFIELD
        } else {
            dur::END_OF_TURN
        },
        ..CeRecord::ZERO
    };
    rec.set_controller(ev.seat());
    rec.set_flags(flag::LOCKED);
    rec
}

/// `CeRecord.dur_kind` (CR 611.2a, 611.2b; 06 "Durations").
pub mod dur {
    /// No duration: lasts until something ends it.
    pub const INDEFINITE: u8 = 0;
    /// Until end of turn: ends in the cleanup step (CR 514.2).
    pub const END_OF_TURN: u8 = 1;
    /// Until a step: `until` is the step code; ends when that step begins.
    pub const UNTIL_STEP: u8 = 2;
    /// Until an object leaves the battlefield: `until` is its ObjRef. Phasing out is no zone
    /// change (CR 702.26d), so it goes on then; [`WHILE_PHASED_IN`] ends.
    pub const WHILE_ON_BATTLEFIELD: u8 = 3;
    /// For as long as an object's controller stays the record's controller.
    pub const WHILE_CONTROLLED: u8 = 4;
    /// Until the record's controller's next turn begins (CR 611.2b).
    pub const UNTIL_YOUR_NEXT_TURN: u8 = 5;
    /// Until end of combat: ends as the combat phase ends (CR 511.3).
    pub const END_OF_COMBAT: u8 = 6;
    /// Until the turn of the seat in `until` begins: a player-control effect
    /// waits for that seat's next turn taken (CR 724.1, 724.1b).
    pub const NEXT_TURN_OF: u8 = 7;
    /// For as long as an object remains tapped on the battlefield: `until` is
    /// its ObjRef (CR 611.2b, 400.7).
    pub const WHILE_TAPPED: u8 = 8;
    /// For as long as the one object in `scope` has a counter of the kind
    /// whose id is `until` (CR 611.2b, 122.1, 400.7).
    pub const WHILE_COUNTER: u8 = 9;
    /// For as long as an object stays on the battlefield and phased in: `until` is its ObjRef
    /// (CR 611.2b, 702.26f).
    pub const WHILE_PHASED_IN: u8 = 10;
    /// Until the card in exile whose ObjRef is `until` is cast from there (CR 611.2a): the cast ends it
    /// as the spell becomes cast (CR 601.2i), no check does. A stale `until` proves nothing: a card that
    /// left exile another way was not cast, and the effect goes on.
    pub const UNTIL_CAST: u8 = 11;
    /// For as long as the card in exile whose ObjRef is `until` stays there, on the one object in
    /// `scope` (CR 702.99c): "encoded". It ends with either object, whoever controls the other.
    pub const WHILE_IN_EXILE: u8 = 12;
    /// Until the end of the record's controller's next turn (CR 611.2a, 514.2): `until` is the number of
    /// the turn it was made in, which is never that turn. It ends in the cleanup step; when that
    /// player has left the game, as the turn would have begun (CR 800.4m).
    pub const END_OF_YOUR_NEXT_TURN: u8 = 13;
    /// For as long as the record's controller controls an object and it remains tapped: `until` is its
    /// ObjRef. It ends with the first of [`WHILE_CONTROLLED`] and [`WHILE_TAPPED`] that would (CR 611.2b).
    pub const WHILE_CONTROLLED_AND_TAPPED: u8 = 14;

    /// Whether `kind` ends as another seat than the record's controls the object in `until`.
    pub const fn needs_control(kind: u8) -> bool {
        matches!(kind, WHILE_CONTROLLED | WHILE_CONTROLLED_AND_TAPPED)
    }

    /// Whether `kind` ends as the object in `until` is untapped.
    pub const fn needs_tapped(kind: u8) -> bool {
        matches!(kind, WHILE_TAPPED | WHILE_CONTROLLED_AND_TAPPED)
    }

    /// Until the next combat phase of whoever controls the one object in `scope` by then ends (CR 611.2a, 109.4,
    /// 511.3). Made in a combat phase, `until` is that phase ([`combat_phase`]), which is not the next; else
    /// [`OF_ITS_CONTROLLER`]. It ends with its object too (CR 400.7).
    pub const END_OF_COMBAT_OF: u8 = 15;

    /// Until the record's controller pays for its end (CR 116.2c, 611.2a): a special action ends it, no check
    /// does while its one object is there. The cost is the program's, by the record's routine and part.
    pub const UNTIL_PAID: u8 = 19;

    /// During the next turn of the seat in `until`, never the turn it was made in (CR 611.2a, 500.7). Made, it
    /// waits ([`asleep`]). As that turn begins the record is written again as [`END_OF_TURN`] with its own
    /// timestamp; a turn that is skipped is not that turn, and when that player has left the game it ends as
    /// the turn would have begun (CR 800.4m).
    pub const DURING_NEXT_TURN_OF: u8 = 20;

    /// During the added combat phase it was made with (CR 500.8, 611.2a). Made, it waits ([`asleep`]); `until` is how
    /// many added combat phases of the turn waited then, that one among them. They run newest first, so it is the one
    /// that begins as that many wait. The record is then written again as [`END_OF_COMBAT`] with its own timestamp;
    /// it ends with a phase that is skipped (CR 500.11), and in the cleanup step of a turn that has none any more.
    pub const DURING_ADDED_COMBAT: u8 = 21;

    /// For as long as the one object in `scope` remains tapped on the battlefield: `until` is 0
    /// (CR 611.2b, 400.7). Ends permanently as soon as that object untaps or leaves; tapping it
    /// again does not resume the effect.
    pub const WHILE_AFFECTED_TAPPED: u8 = 22;

    /// During the extra turn that was added alongside it (CR 500.7, 611.2a). Made, it waits
    /// ([`asleep`]); `until` is the extra turn's tag (`1..=15`, `turn_plan.extra_turns`). When
    /// that turn begins the record is written again as [`END_OF_TURN`] with its own timestamp;
    /// when that turn is skipped or dropped (CR 500.11, 800.4j) the record ends.
    pub const DURING_EXTRA_TURN: u8 = 23;

    /// The `until` of [`DURING_NEXT_TURN_OF`] for "its controller's next turn" (CR 611.2a, 109.4), and of an
    /// [`END_OF_COMBAT_OF`] that no combat phase saw made: the turn of
    /// whoever controls the one object in `scope` as that turn begins, not as the effect is made.
    pub const OF_ITS_CONTROLLER: u32 = 0xFF;

    /// Whether an effect of duration `kind` is made and does nothing yet (CR 611.2a): the one answer that
    /// each reader of the records asks.
    #[inline]
    pub fn asleep(kind: u8) -> bool {
        // Engine point (CR 611.2a): wrong, it applies from the moment it is made.
        kind == DURING_NEXT_TURN_OF && !crate::mutant::on("next-turn-effect-applies-at-once")
            || kind == DURING_ADDED_COMBAT
            || kind == DURING_EXTRA_TURN
    }

    /// The name of the combat phase numbered `phase` (from 1) of turn `turn`, in which `seat` is active.
    pub const fn combat_phase(seat: u8, phase: u8, turn: u32) -> u32 {
        seat as u32 | (phase as u32) << 8 | turn << 16
    }

    /// The seat that is active in the combat phase named `phase` ([`combat_phase`]).
    pub const fn combat_seat(phase: u32) -> u8 {
        phase as u8
    }

    /// Whether the turn of seat `active` is the "your next turn" of `seat` (CR 611.2a), for what was made
    /// in this same turn (`made_now`) or an earlier one. An extra turn is one (CR 500.7).
    pub const fn is_your_next_turn(seat: u8, active: u8, made_now: bool) -> bool {
        seat == active && !made_now
    }

    /// Whether `kind` is a "for as long as" duration, which ends as soon as its condition is false (CR 611.2b).
    pub const fn is_while(kind: u8) -> bool {
        matches!(
            kind,
            WHILE_ON_BATTLEFIELD
                | WHILE_CONTROLLED
                | WHILE_COUNTER
                | WHILE_TAPPED
                | WHILE_CONTROLLED_AND_TAPPED
                | WHILE_AFFECTED_TAPPED
                | WHILE_PHASED_IN
                | WHILE_IN_EXILE
        )
    }

    /// Whether a record of `kind` ends only at a named point (the cleanup,
    /// a step or a turn beginning, the end of combat), never at a plain
    /// check: the header's `ce_clock` class. Every other kind, a value past
    /// the table included, is tested at every check (`ce_watch`), so an
    /// unknown kind is never skipped (06 "Durations", D-P3).
    pub const fn is_clock(kind: u8) -> bool {
        matches!(
            kind,
            END_OF_TURN
                | UNTIL_STEP
                | UNTIL_YOUR_NEXT_TURN
                | END_OF_COMBAT
                | NEXT_TURN_OF
                | END_OF_YOUR_NEXT_TURN
                | END_OF_COMBAT_OF
                | DURING_NEXT_TURN_OF
                | DURING_ADDED_COMBAT
                | DURING_EXTRA_TURN
        )
    }
}

/// The header offset of `ce_clock` (`clock`) or `ce_watch`.
const fn live_at(clock: bool) -> usize {
    if clock {
        header_at::CE_CLOCK
    } else {
        header_at::CE_WATCH
    }
}

/// u16 words of a staged record.
pub const RECORD_WORDS: usize = CeRecord::SIZE / 2;

/// Bit of [`CeRecord`]'s `layer`: `regs[2]` names the keywords the effect gives none of its objects,
/// which could not have them as it was made (CR 113.11; `gx_prog::cant_have::code`).
pub const LEAVES_OUT: u8 = 1 << 7;

/// The layer code of `r`: the one reader of its `layer`.
#[inline(always)]
pub const fn record_layer(r: &CeRecord) -> u8 {
    r.layer & !LEAVES_OUT
}

/// The code of the keywords `r` leaves out, 0 for a record that gives all it says (CR 113.11).
#[inline(always)]
pub const fn left_out(r: &CeRecord) -> u8 {
    if r.layer & LEAVES_OUT != 0 {
        r.regs[2] as u8
    } else {
        0
    }
}

/// `r` without the keywords of `code`; with nothing left out it is `r` to the byte.
#[must_use]
pub const fn leaving_out(mut r: CeRecord, code: u8) -> CeRecord {
    if code != 0 {
        r.layer |= LEAVES_OUT;
        r.regs[2] = code as i16;
    }
    r
}

/// The record as its 28 spec bytes (field order is byte order).
pub fn record_to_bytes(r: &CeRecord) -> [u8; CeRecord::SIZE] {
    let mut b = [0u8; CeRecord::SIZE];
    let mut w = Put { b: &mut b, at: 0 };
    w.put(&r.src.to_le_bytes());
    w.put(&r.scope.to_le_bytes());
    w.put(&r.ts.to_le_bytes());
    w.put(&r.until.to_le_bytes());
    w.put(&r.routine.to_le_bytes());
    w.put(&[r.part, r.layer, r.bits_controller, r.dur_kind]);
    for x in r.regs {
        w.put(&x.to_le_bytes());
    }
    b
}

/// The record from its 28 spec bytes.
pub fn record_from_bytes(b: &[u8; CeRecord::SIZE]) -> CeRecord {
    let mut t = Take { b, at: 0 };
    let mut r = CeRecord::ZERO;
    r.src = t.u32();
    r.scope = t.u32();
    r.ts = t.u32();
    r.until = t.u32();
    r.routine = t.u16();
    r.part = t.u8();
    r.layer = t.u8();
    r.bits_controller = t.u8();
    r.dur_kind = t.u8();
    for x in &mut r.regs {
        // Fits: a 16-bit table cell reinterpreted as the i16 it was written from.
        *x = t.u16() as i16;
    }
    r
}

/// The record from 14 staged u16 words.
pub fn record_from_words(w: &[u16]) -> Option<CeRecord> {
    let mut b = [0u8; CeRecord::SIZE];
    for (pair, x) in b
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(w.get(..RECORD_WORDS)?)
    {
        *pair = x.to_le_bytes();
    }
    Some(record_from_bytes(&b))
}

/// Stages `r` as 14 u16 words (the `CeAdd` payload).
pub fn record_to_words(r: &CeRecord, out: &mut [u16]) -> bool {
    let b = record_to_bytes(r);
    let Some(dst) = out.get_mut(..RECORD_WORDS) else {
        return false;
    };
    for (x, pair) in dst.iter_mut().zip(b.as_chunks::<2>().0) {
        *x = u16::from_le_bytes(*pair);
    }
    true
}

struct Put<'a> {
    b: &'a mut [u8],
    at: usize,
}
impl Put<'_> {
    fn put(&mut self, x: &[u8]) {
        if let Some(d) = self.b.get_mut(self.at..self.at + x.len()) {
            d.copy_from_slice(x);
        }
        self.at += x.len();
    }
}
struct Take<'a> {
    b: &'a [u8],
    at: usize,
}
impl Take<'_> {
    fn u8(&mut self) -> u8 {
        let v = self.b.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        v
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes([self.u8(), self.u8()])
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes([self.u8(), self.u8(), self.u8(), self.u8()])
    }
}

fn bit(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

fn set_bit(words: &mut [u32], i: usize, on: bool) {
    if let Some(w) = words.get_mut(i / 32) {
        if on {
            *w |= 1 << (i % 32);
        } else {
            *w &= !(1 << (i % 32));
        }
    }
}

impl<B: MarkOps> Regions<'_, B> {
    pub(super) fn save_ce(&mut self, k: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let b = match self.ce.get(k) {
            Some(r) => record_to_bytes(r),
            None => return Err(EmitError::BadOperand(K::CeAdd)),
        };
        self.save::<{ region::CE }>(k as u16, 0, &b, ev)
    }

    fn save_ce_word(&mut self, target: u16, word: usize, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = if target == CE_FREE_TARGET {
            self.ce_free.get(word)
        } else {
            self.locked_free.get(word)
        };
        let w = w.copied().ok_or(EmitError::BadOperand(K::CeEnd))?;
        self.save::<{ region::CE }>(target, 4 * word, &w.to_le_bytes(), ev)
    }

    /// The header's `ce_clock` (`clock`) or `ce_watch` (06 "Durations").
    fn ce_count(&self, clock: bool) -> u16 {
        let h = &*self.header;
        if clock { h.ce_clock } else { h.ce_watch }
    }

    fn set_ce_count(&mut self, clock: bool, v: u16) {
        let h = &mut *self.header;
        if clock {
            h.ce_clock = v
        } else {
            h.ce_watch = v
        }
    }

    fn set_words(&self) -> usize {
        self.locked.len() / scope::SETS as usize
    }

    fn touched_src(&self, src: u32) -> Touched {
        Touched {
            slot: crate::store::resolve(self.slots, ObjRef::from_u32(src)),
            ..Touched::default()
        }
    }

    /// `CeAdd` (CR 611.2): writes a staged record into a free row.
    pub(super) fn fold_ce_add(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = ev.c() as usize;
        let bad = EmitError::BadOperand(K::CeAdd);
        if k >= self.ce.len() || !bit(self.ce_free, k) {
            return Err(bad);
        }
        let at = ev.a as usize;
        let mut rec = if ev.flags() & ADD_MADE != 0 {
            made_record(ev)
        } else {
            payload.get(at..).and_then(record_from_words).ok_or(bad)?
        };
        let words = self.set_words();
        let set = scope::set(rec.scope);
        if let Some(s) = set
            && (!bit(self.locked_free, s) || payload.len() < at + RECORD_WORDS + 2 * words)
        {
            return Err(bad);
        }
        // The live count of the record's class (06 "Durations", D-P3): a
        // lost count would skip a needed end, so it never saturates.
        let clock = dur::is_clock(rec.dur_kind);
        let live = self.ce_count(clock).checked_add(1).ok_or(bad)?;
        let patch = patch::ce_patch(&rec);
        // Journal, then write (a failed emit changes nothing).
        self.patch_hold_save(patch, K::CeAdd, ev.batch)?;
        self.save_ce(k, ev.batch)?;
        self.save_ce_word(CE_FREE_TARGET, k / 32, ev.batch)?;
        self.save_header(live_at(clock), 2, ev.batch)?;
        let keep = ev.flags() & ADD_KEEP_TS != 0;
        if !keep {
            self.save_header(header_at::NEXT_TS, 4, ev.batch)?;
        }
        if let Some(s) = set {
            self.save_ce_word(LOCKED_FREE_TARGET, s / 32, ev.batch)?;
            for w in 0..words {
                self.save_word(pool::LOCKED, s * words + w, ev.batch)?;
            }
            let staged = payload
                .get(at + RECORD_WORDS..at + RECORD_WORDS + 2 * words)
                .ok_or(bad)?;
            let dst = self.locked.get_mut(s * words..(s + 1) * words).ok_or(bad)?;
            for (d, pair) in dst.iter_mut().zip(staged.as_chunks::<2>().0) {
                *d = pair[0] as u32 | (pair[1] as u32) << 16;
            }
            set_bit(self.locked_free, s, false);
        }
        if !keep {
            rec.ts = self.header.next_ts;
            self.header.next_ts = self.header.next_ts.wrapping_add(1);
            // Engine point (CR 613.7n): the effect is stamped before an
            // object this resolution already put onto the battlefield.
            if crate::mutant::on("put-effect-stamped-first") {
                rec.ts = rec.ts.wrapping_sub(2);
            }
            // Engine point (CR 613.7b): wrong, the effect takes the timestamp
            // its source object has, not the moment it is created.
            if crate::mutant::on("effect-stamped-at-source")
                && let Some(si) = crate::store::resolve(self.slots, ObjRef::from_u32(rec.src))
                && let Some(s) = self.slots.get(usize::from(si))
            {
                rec.ts = s.timestamp;
            }
        }
        let src = rec.src;
        if let Some(row) = self.ce.get_mut(k) {
            *row = rec;
        }
        set_bit(self.ce_free, k, false);
        self.set_ce_count(clock, live);
        self.patch_hold_put(patch);
        Ok((ObjRef::NONE, self.touched_src(src)))
    }

    /// CR 400.7a, 112.4: a permanent spell moving from the stack to the
    /// battlefield (`from`, `to`; never a `Create`) carries its effects to the
    /// permanent. Journals every live record whose scope is the spell `old`
    /// and says whether the move carries; [`Self::ce_carry_put`] rewrites the
    /// scopes once the move is made.
    pub(super) fn ce_carry_save(
        &mut self,
        old: u32,
        (from, to): (u8, u8),
        create: bool,
        batch: u16,
    ) -> Result<bool, EmitError> {
        if create || from != zone::stack(self.n) || to != zone::battlefield(self.n) {
            return Ok(false);
        }
        for k in 0..self.ce.len() {
            if !bit(self.ce_free, k) && self.ce.get(k).is_some_and(|r| r.scope == old) {
                self.save_ce(k, batch)?;
            }
        }
        Ok(true)
    }

    /// CR 400.7a, 112.4: effects that changed the characteristics or
    /// controller of a permanent spell keep applying to the permanent it
    /// becomes: each live record scoped to the spell `old` now names `new`.
    /// Its timestamp is the effect's own and does not change.
    pub(super) fn ce_carry_put(&mut self, old: u32, new: ObjRef) -> bool {
        let mut any = false;
        if crate::mutant::on("ce-carry-dropped") {
            return any;
        }
        for k in 0..self.ce.len() {
            if !bit(self.ce_free, k)
                && let Some(r) = self.ce.get_mut(k)
                && r.scope == old
            {
                // Wrong engine (CR 112.4): only a control effect carries (layer 2).
                if r.layer != 3 && crate::mutant::on("ce-carry-control-only") {
                    continue;
                }
                r.scope = new.to_u32();
                any = true;
            }
        }
        any
    }

    /// `CeEnd` (CR 611.2b, 514.2): frees a record and its locked set.
    pub(super) fn fold_ce_end(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = ev.c() as usize;
        if k >= self.ce.len() || bit(self.ce_free, k) {
            return Err(EmitError::BadOperand(K::CeEnd));
        }
        let rec = self.ce.get(k).copied().unwrap_or(CeRecord::ZERO);
        let clock = dur::is_clock(rec.dur_kind);
        let live = self
            .ce_count(clock)
            .checked_sub(1)
            .ok_or(EmitError::BadOperand(K::CeEnd))?;
        let words = self.set_words();
        let patch = patch::ce_patch(&rec);
        self.patch_drop_save(patch, K::CeEnd, ev.batch)?;
        self.save_ce(k, ev.batch)?;
        self.save_ce_word(CE_FREE_TARGET, k / 32, ev.batch)?;
        self.save_header(live_at(clock), 2, ev.batch)?;
        if let Some(s) = scope::set(rec.scope) {
            self.save_ce_word(LOCKED_FREE_TARGET, s / 32, ev.batch)?;
            for w in 0..words {
                self.save_word(pool::LOCKED, s * words + w, ev.batch)?;
            }
            if let Some(d) = self.locked.get_mut(s * words..(s + 1) * words) {
                d.fill(0);
            }
            set_bit(self.locked_free, s, true);
        }
        if let Some(row) = self.ce.get_mut(k) {
            *row = CeRecord::ZERO;
        }
        set_bit(self.ce_free, k, true);
        self.set_ce_count(clock, live);
        self.patch_drop_put(patch);
        Ok((ObjRef::NONE, self.touched_src(rec.src)))
    }
}

/// Rollback's side of [`region::CE`]: writes `p` back at (`target`, `off`)
/// and sets dirty `CE` on the records' sources. False on a bad record.
pub(super) fn restore<B>(
    r: &mut Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    // A record, a free mask or a locked set moves back (derived.rs).
    d.bump_ce_records();
    if target == CE_FREE_TARGET || target == LOCKED_FREE_TARGET {
        let words = if target == CE_FREE_TARGET {
            &mut *r.ce_free
        } else {
            &mut *r.locked_free
        };
        if !off.is_multiple_of(4) {
            return false;
        }
        let (Some(w), Ok(v)) = (words.get_mut(off / 4), <[u8; 4]>::try_from(p)) else {
            return false;
        };
        *w = u32::from_le_bytes(v);
        return true;
    }
    let k = target as usize;
    let Some(row) = r.ce.get(k) else {
        return false;
    };
    if off + p.len() > CeRecord::SIZE {
        return false;
    }
    let mut b = record_to_bytes(row);
    let old_src = row.src;
    if let Some(dst) = b.get_mut(off..off + p.len()) {
        dst.copy_from_slice(p);
    }
    let rec = record_from_bytes(&b);
    for src in [old_src, rec.src] {
        if let Some(s) = crate::store::resolve(r.slots, ObjRef::from_u32(src)) {
            d.set_dirty_slot(s as usize, facet::CE);
        }
    }
    if let Some(row) = r.ce.get_mut(k) {
        *row = rec;
    }
    true
}
