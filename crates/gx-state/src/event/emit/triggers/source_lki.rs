//! `SourceLki` fold (ordinal 93; CR 113.7a, 608.2h; D17): a stack ability
//! whose source has left its zone takes a reference on the source's `Lki` row,
//! shared by equal image, and holds row + 1 in `cast_flags` bits 0 to 12.
//! Activated and triggered abilities alike; `PopStack` releases the reference
//! and `CopyStack` takes one more (CR 707.10).
//!
//! With cause bit [`source_lki_cause::PAID`] the departed object is not the
//! source but the one an activated ability's cost named (the creature a
//! station cost tapped, CR 702.184a, 602.2b): its row goes in `pile`, bits 0
//! to 12 (the activated ability holds no pile, CR 731), and `PopStack` and
//! `CopyStack` count it with the rest (CR 608.2h, 113.7a).
//!
//! All validation and journal saves happen before the first store write.

use super::lki::lki_ref;
use super::*;
use crate::event::push_ability::LKI_MASK;

/// `SourceLki.cause` bits.
pub mod source_lki_cause {
    /// The image is followed by the departed source's facts word, 4 u16
    /// words (D-ARCH1); a payload without it reads as today.
    pub const FACTS: u8 = 1;
    /// The image is of the object the activated ability's cost named (its
    /// choice word 0), held in `pile` instead of `cast_flags`.
    pub const PAID: u8 = 2;
}

impl<B: MarkOps> Regions<'_, B> {
    /// `SourceLki` (CR 113.7a, 608.2h): the 36-word image at `ev.a` is the
    /// departure of stack ability `ev.b`'s source (`old`), which must match
    /// the ability's `stack_source` (CR 400.7: a new object has no relation
    /// to the old one). A holder that already has a row writes nothing.
    pub(in crate::event::emit) fn fold_source_lki(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::SourceLki);
        let si = self.live(ev.b)?;
        let paid = ev.cause & source_lki_cause::PAID != 0;
        let slot = self
            .slots
            .get(si)
            .filter(|s| s.zone == zone::stack(self.n) && s.stack_source != 0)
            .filter(|s| !paid || s.cast_flags & crate::event::push_ability::ACTIVATED != 0)
            .copied()
            .ok_or(bad)?;
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let img = words_to_bytes::<{ Lki::SIZE }>(words).ok_or(bad)?;
        let facts = if ev.cause & source_lki_cause::FACTS != 0 {
            let w = words.get(LKI_WORDS..).ok_or(bad)?;
            Some(crate::facts::from_words(w).ok_or(bad)?)
        } else {
            None
        };
        let held = if paid { slot.pile } else { slot.cast_flags };
        let named = if paid {
            // Choice word 0 is the object the cost named (`power_x`).
            crate::event::stack_word::run(slot.choice_at)
                .and_then(|(first, _)| self.choices.get(first).copied())
                .unwrap_or(0)
        } else {
            slot.stack_source
        };
        if lki_from_bytes(&img).old != named {
            return Err(bad);
        }
        if held & LKI_MASK != 0 {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let (row, fresh) = self.lki_find(&img, None).ok_or(lki_full(1))?;
        // `Lki` rows are far below the mask's 8191, but a row that did not fit
        // is refused rather than truncated (D17).
        if lki_ref(row as u16) > LKI_MASK {
            return Err(bad);
        }
        // Journal everything first (all or nothing).
        let mut spills = Spills::EMPTY;
        if fresh {
            self.spills_counters(&mut spills, named)?;
            self.spills_attached(&mut spills, named)?;
            self.spills_blocking(&mut spills, named);
        }
        self.spills_save(&mut spills, Some((row, fresh)), facts, ev.batch)?;
        self.patch_hold_save(
            lki::lki_img_patch_fresh(fresh, &img),
            K::SourceLki,
            ev.batch,
        )?;
        self.lki_save(row, fresh, ev.batch)?;
        let at = if paid {
            slot_at::PILE
        } else {
            slot_at::CAST_FLAGS
        };
        self.save_slot(si, at, 2, ev.batch)?;
        // Then write.
        self.lki_hold(row, fresh, &img, 1, facts, &mut spills);
        if let Some(x) = self.slots.get_mut(si) {
            let f = if paid { &mut x.pile } else { &mut x.cast_flags };
            *f = (*f & !LKI_MASK) | (lki_ref(row as u16) & LKI_MASK);
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}
