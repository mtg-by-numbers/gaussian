//! `StackWord` pools 1 and 2 (05 "Divide at cast", "Announce"; CR 601.2b,
//! 601.2d, 107.3): the choice pool, a stack object's mode word and its
//! divided shares, and its announced X.
//!
//! A choice run is named by the slot's `choice_at` in the targets codec
//! ([`stack_word::at`], [`stack_word::run`]): first entry + 1, count - 1. A
//! triggered ability whose only word would be that of a one-entry event group
//! has no run: its `choice_at` is a [`stack_word::lone`] word (#6576).
//! Word 0 of a run is the mode word (601.2b); shares are u16, two to a
//! word, after it (word 1 + i / 2, the low half for even i). X is not in the
//! pool: pool 2 writes the slot's `cast_x`.
//!
//! Every check and every save comes before the first write (all or
//! nothing, gx-5f3b).

use super::*;

/// `StackWord` pool bits 20 to 23 of the choice pool.
pub const CHOICES: u32 = 1;
/// `StackWord` pool bits 20 to 23 that write the slot's `cast_x`.
pub const X: u32 = 2;
/// `StackWord` pool bits 20 to 23 that write the spell's kick bits in `cast_flags`.
pub const FLAGS: u32 = 3;
/// Bits 0 to 9 of a spell's `cast_flags`: bit 0 kicker 0 paid, bit 1 kicker 1
/// paid, bits 2 to 9 multikicker count (CR 702.33a-f).
pub const KICK_MASK: u16 = 0x03FF;

/// The choice-pool word index (within a run) and half of share `i`.
pub const fn share_at(i: usize) -> (usize, bool) {
    (1 + i / 2, i % 2 == 1)
}

/// The choice words a run needs for `shares` divided shares.
pub const fn run_words(shares: usize) -> usize {
    1 + shares.div_ceil(2)
}

impl<B: MarkOps> Regions<'_, B> {
    /// `StackWord` with pool [`CHOICES`] or [`X`] on the stack object in
    /// slot `si`; `fold_stack_word` checked the object and the index.
    pub(super) fn fold_choice_word(
        &mut self,
        ev: &Event,
        si: usize,
        index: usize,
        count: usize,
    ) -> Result<(), EmitError> {
        let k = K::StackWord;
        let pool = ev.c() >> 20;
        let release = ev.c() & stack_word::RELEASE != 0;
        if pool == X {
            if release || index != 0 || count != 1 || ev.b > u32::from(u16::MAX) {
                return Err(EmitError::BadOperand(k));
            }
            self.save_slot(si, slot_at::CAST_X, 2, ev.batch)?;
            if let Some(sl) = self.slots.get_mut(si) {
                sl.cast_x = ev.b as u16;
            }
            return Ok(());
        }
        if pool == FLAGS {
            let is_ability = self.slots.get(si).is_some_and(|sl| sl.stack_source != 0);
            if release || is_ability || index != 0 || count != 1 || ev.b > u32::from(KICK_MASK) {
                return Err(EmitError::BadOperand(k));
            }
            self.save_slot(si, slot_at::CAST_FLAGS, 2, ev.batch)?;
            if let Some(sl) = self.slots.get_mut(si) {
                sl.cast_flags = (sl.cast_flags & !KICK_MASK) | (ev.b as u16 & KICK_MASK);
            }
            return Ok(());
        }
        if pool != CHOICES {
            return Err(EmitError::BadOperand(k));
        }
        let choice_at = self.slots.get(si).map_or(0, |sl| sl.choice_at);
        let at = stack_word::run(choice_at);
        let lone = stack_word::lone_of(choice_at).is_some();
        // A lone event object is released first, as a run of another length is: a word
        // written over it would lose it.
        if release && at.is_none() && !lone || !release && lone {
            return Err(EmitError::BadOperand(k));
        }
        if release {
            let plan = self.choice_release_save(si, ev.batch)?;
            self.choice_release_put(si, plan);
            return Ok(());
        }
        let (first, fresh) = match at {
            None => (self.choice_find_run(count)?, true),
            Some((f, n)) if n == count => (f, false),
            Some(_) => return Err(EmitError::BadOperand(k)),
        };
        let e = first + index;
        if e >= self.choices.len() {
            return Err(EmitError::BadOperand(k));
        }
        if fresh {
            self.choice_save_free(first, first + count, ev.batch)?;
            self.save_slot(si, slot_at::CHOICE_AT, 2, ev.batch)?;
        }
        self.save_word(pool::CHOICES, e, ev.batch)?;
        if fresh {
            for i in first..first + count {
                self.choice_put_free(i, false);
            }
            if let Some(sl) = self.slots.get_mut(si) {
                sl.choice_at = stack_word::at(first, count);
            }
        }
        if let Some(w) = self.choices.get_mut(e) {
            *w = ev.b;
        }
        Ok(())
    }

    /// The save half of freeing slot `si`'s choice run (every way a stack
    /// object leaves the stack): journals the run, its free words and
    /// `choice_at`, writes nothing, and returns the run for
    /// [`Self::choice_release_put`].
    pub(super) fn choice_release_save(
        &mut self,
        si: usize,
        ev: u16,
    ) -> Result<Option<(usize, usize)>, EmitError> {
        let at = self.slots.get(si).map_or(0, |sl| sl.choice_at);
        if stack_word::lone_of(at).is_some() {
            // No choice word to free: the plan of no entry clears `choice_at`.
            self.save_slot(si, slot_at::CHOICE_AT, 2, ev)?;
            return Ok(Some((0, 0)));
        }
        let Some((first, count)) = stack_word::run(at) else {
            return Ok(None);
        };
        let end = (first + count).min(self.choices.len());
        for i in first..end {
            self.save_word(pool::CHOICES, i, ev)?;
        }
        self.choice_save_free(first, end, ev)?;
        self.save_slot(si, slot_at::CHOICE_AT, 2, ev)?;
        Ok(Some((first, end)))
    }

    /// The write half: zeroes and frees the run, clears `choice_at`.
    pub(super) fn choice_release_put(&mut self, si: usize, plan: Option<(usize, usize)>) {
        let Some((first, end)) = plan else {
            return;
        };
        for i in first..end {
            if let Some(w) = self.choices.get_mut(i) {
                *w = 0;
            }
            self.choice_put_free(i, true);
        }
        if let Some(sl) = self.slots.get_mut(si) {
            sl.choice_at = 0;
        }
    }

    fn choice_free_bit(&self, i: usize) -> bool {
        self.choices_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) != 0)
    }

    pub(super) fn choice_save_free(
        &mut self,
        first: usize,
        end: usize,
        ev: u16,
    ) -> Result<(), EmitError> {
        if first >= end {
            return Ok(());
        }
        for w in first / 32..=(end - 1) / 32 {
            if w < self.choices_free.len() {
                self.save_word(pool::CHOICES_FREE, w, ev)?;
            }
        }
        Ok(())
    }

    pub(super) fn choice_put_free(&mut self, i: usize, free: bool) {
        if let Some(w) = self.choices_free.get_mut(i / 32) {
            if free {
                *w |= 1 << (i % 32);
            } else {
                *w &= !(1 << (i % 32));
            }
        }
    }

    pub(super) fn choice_find_run(&self, count: usize) -> Result<usize, EmitError> {
        let len = self.choices.len();
        (0..len.saturating_sub(count - 1))
            .find(|&f| (f..f + count).all(|i| self.choice_free_bit(i)))
            .ok_or(EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: count as u32,
                free: 0,
            }))
    }
}
