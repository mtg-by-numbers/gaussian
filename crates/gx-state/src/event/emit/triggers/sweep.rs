//! The trigger-record sweeps of `ZoneMove`, `PushSpell` and `TurnBegin` (08
//! "Lifetimes", REVIEW-main F24), and the `MARK_SRC` hint that lets a move of
//! an object no record names skip its sweep.

use super::*;
use crate::facts;

/// Which trigger records a sweep frees.
#[derive(Clone, Copy)]
pub(in crate::event::emit) enum Sweep {
    /// Every row naming this departed object (CR 400.7): `ZoneMove`.
    Stale(u32),
    /// Every once-each-turn row off the stack (CR 603.2h): `TurnBegin`.
    Spent,
}

/// The rows a sweep journaled, as free-mask words: [`Regions::marks_sweep_put`]
/// frees these and walks no record; a sweep that found nothing (`any` clear)
/// costs the put one test.
#[derive(Clone, Copy)]
pub(in crate::event::emit) struct Swept {
    words: [u32; WORDS],
    any: bool,
}

/// Free-mask words of the record table at the widest layout (S/8 rows).
const WORDS: usize = crate::store::n8::S / 8 / 32;

impl Swept {
    /// Nothing swept.
    pub(in crate::event::emit) const NONE: Self = Self {
        words: [0; WORDS],
        any: false,
    };
}

impl<B: MarkOps> Regions<'_, B> {
    /// Whether used trigger record `i` goes in sweep `w`.
    fn mark_swept(&self, i: usize, w: Sweep) -> bool {
        self.trig_records.get(i).is_some_and(|m| match w {
            Sweep::Stale(o) => m.source == o,
            Sweep::Spent => m.on_stack() == 0,
        })
    }

    /// The used rows of free-mask word `k`.
    fn used_word(&self, k: usize) -> u32 {
        self.trig_free.get(k).map_or(0, |w| !w)
    }

    /// Whether a record may name the object `o` as its source: its slot has
    /// the `MARK_SRC` hint ([`Self::mark_src_save`] sets it with the record).
    fn may_be_source(&self, o: u32) -> bool {
        let si = usize::from(ObjRef::from_u32(o).slot);
        self.facts
            .get(si)
            .is_some_and(|w| w & facts::MARK_SRC.mask() != 0)
    }

    /// Journals the trigger records sweep `w` frees and returns them;
    /// `None` sweeps nothing, and so does a `Stale` sweep of an object whose
    /// slot lacks the `MARK_SRC` hint (no record names it: one facts-word
    /// read). It walks the used rows only, a free-mask word at a time, so a
    /// table with no used row costs one test per 32 rows and no scan.
    pub(in crate::event::emit) fn marks_sweep_save(
        &mut self,
        w: Option<Sweep>,
        ev: u16,
    ) -> Result<Swept, EmitError> {
        let mut out = Swept::NONE;
        let w = match w {
            Some(Sweep::Stale(o)) if !self.may_be_source(o) => return Ok(out),
            Some(w) => w,
            None => return Ok(out),
        };
        for (k, hit) in out.words.iter_mut().enumerate().take(self.trig_free.len()) {
            let mut m = self.used_word(k);
            while m != 0 {
                let i = 32 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                if !self.mark_swept(i, w) {
                    continue;
                }
                if *hit == 0 {
                    self.free_word::<{ region::PENDING }>(target::MARKS_FREE, k, ev)?;
                }
                *hit |= 1 << (i % 32);
                out.any = true;
                let prior = self.trig_records.get(i).copied().ok_or(full(1))?;
                let b = mark_to_bytes(&prior);
                self.save_row::<{ region::PENDING }>(target::MARKS, TrigMark::SIZE * i, &b, ev)?;
            }
        }
        Ok(out)
    }

    /// Frees the rows [`Self::marks_sweep_save`] journaled.
    pub(in crate::event::emit) fn marks_sweep_put(&mut self, swept: Swept) {
        if !swept.any {
            return;
        }
        for (k, &word) in swept.words.iter().enumerate() {
            let mut m = word;
            while m != 0 {
                let i = 32 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                self.set_bit(region::PENDING, target::MARKS_FREE, i, true);
                if let Some(x) = self.trig_records.get_mut(i) {
                    *x = TrigMark::ZERO;
                }
            }
        }
    }

    /// Journals the facts word of the slot that record source `source` names
    /// before a record naming it is written, when the slot lacks the
    /// `MARK_SRC` hint (08 "Lifetimes"); with the hint already set nothing is
    /// journalled. [`Self::mark_src_put`] sets it.
    pub(in crate::event::emit) fn mark_src_save(
        &mut self,
        source: u32,
        ev: u16,
    ) -> Result<(), EmitError> {
        let si = usize::from(ObjRef::from_u32(source).slot);
        if self
            .facts
            .get(si)
            .is_some_and(|w| w & facts::MARK_SRC.mask() == 0)
        {
            self.save_facts(si, ev)?;
        }
        Ok(())
    }

    /// Sets the `MARK_SRC` hint on the slot a record source names (after
    /// [`Self::mark_src_save`]).
    pub(in crate::event::emit) fn mark_src_put(&mut self, source: u32) {
        let si = usize::from(ObjRef::from_u32(source).slot);
        if let Some(w) = self.facts.get_mut(si) {
            *w |= facts::MARK_SRC.mask();
        }
    }
}
