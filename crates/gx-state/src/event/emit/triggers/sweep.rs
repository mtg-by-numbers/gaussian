//! The trigger-record sweeps of `ZoneMove` and `TurnBegin` (08
//! "Lifetimes", REVIEW-main F24).

use super::*;

/// Which trigger records a sweep frees.
#[derive(Clone, Copy)]
pub(in crate::event::emit) enum Sweep {
    /// Every row naming this departed object (CR 400.7): `ZoneMove`.
    Stale(u32),
    /// Every once-each-turn row off the stack (CR 603.2h): `TurnBegin`.
    Spent,
}

/// The rows a sweep journaled, as free-mask words: [`Regions::marks_sweep_put`]
/// frees these and walks no record (a sweep that found nothing costs the
/// put one test per word).
#[derive(Clone, Copy)]
pub(in crate::event::emit) struct Swept([u32; WORDS]);

/// Free-mask words of the record table at the widest layout (S/8 rows).
const WORDS: usize = crate::store::n8::S / 8 / 32;

impl Swept {
    /// Nothing swept.
    pub(in crate::event::emit) const NONE: Self = Self([0; WORDS]);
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

    /// Journals the trigger records sweep `w` frees and returns them;
    /// `None` sweeps nothing. It walks the used rows only, a free-mask word
    /// at a time, so a table with no used row costs one test per 32 rows and
    /// no scan.
    pub(in crate::event::emit) fn marks_sweep_save(
        &mut self,
        w: Option<Sweep>,
        ev: u16,
    ) -> Result<Swept, EmitError> {
        let mut out = Swept::NONE;
        let Some(w) = w else {
            return Ok(out);
        };
        for (k, hit) in out.0.iter_mut().enumerate().take(self.trig_free.len()) {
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
                let prior = self.trig_records.get(i).copied().ok_or(full(1))?;
                let b = mark_to_bytes(&prior);
                self.save_row::<{ region::PENDING }>(target::MARKS, TrigMark::SIZE * i, &b, ev)?;
            }
        }
        Ok(out)
    }

    /// Frees the rows [`Self::marks_sweep_save`] journaled.
    pub(in crate::event::emit) fn marks_sweep_put(&mut self, swept: Swept) {
        for (k, &word) in swept.0.iter().enumerate() {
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
}
