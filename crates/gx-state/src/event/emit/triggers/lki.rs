//! LKI rows held by reference count (D17, CR 608.2h): a pending row's
//! and, once `TriggerPut` hands them over, a triggered ability object's;
//! `PopStack` releases the object's.

use super::*;
use crate::event::push_ability::{ACTIVATED, LKI_MASK};
use crate::store::d06_layers::ChEntry;
use crate::zone::END;

/// An ability object's LKI field for row `r`: `r + 1`, 0 for none.
#[inline]
pub(super) fn lki_ref(r: u16) -> u16 {
    if r == NO_LKI { 0 } else { r.wrapping_add(1) }
}

/// The LKI row of an ability object's field `v` ([`lki_ref`]'s inverse).
#[inline]
pub(super) fn lki_row(v: u16) -> u16 {
    v.checked_sub(1).unwrap_or(NO_LKI)
}

/// Patch id a fresh LKI image will hold (`0` when shared or none).
#[inline(always)]
pub(super) fn lki_img_patch_fresh(fresh: bool, img: &[u8; Lki::SIZE]) -> u8 {
    if fresh { patch::lki_img_patch(img) } else { 0 }
}

impl<B: MarkOps> Regions<'_, B> {
    /// Journals the patch holds of up to two fresh LKI images in `TriggerPend`.
    #[inline(always)]
    pub(super) fn pend_patch_holds_save(
        &mut self,
        sub: (Option<(usize, bool)>, Option<&[u8; Lki::SIZE]>),
        src: (Option<(usize, bool)>, Option<&[u8; Lki::SIZE]>),
        one_row: bool,
        batch: u16,
    ) -> Result<(), EmitError> {
        let p0 = match sub {
            (Some((_, f)), Some(img)) => lki_img_patch_fresh(f, img),
            _ => 0,
        };
        let p1 = match (src, one_row) {
            ((Some((_, f)), Some(img)), false) => lki_img_patch_fresh(f, img),
            _ => 0,
        };
        self.patch_holds_save(&[p0, p1], K::TriggerPend, batch)
    }

    /// Journals LKI row `row`, and for a free row its free word, before
    /// [`Self::lki_hold`]. A hold that finds a live row adds holders and
    /// changes only its `refs` byte, so that hold journals the one byte (16 B
    /// against the row's 72; #391, D17).
    pub(in crate::event::emit) fn lki_save(
        &mut self,
        row: usize,
        fresh: bool,
        ev: u16,
    ) -> Result<(), EmitError> {
        let prior = self.lki.get(row).map(lki_to_bytes).ok_or(lki_full(1))?;
        if fresh {
            self.save_row::<{ region::LKI }, _>(target::LKI, Lki::SIZE * row, &prior, ev)?;
            self.free_word::<{ region::LKI }>(target::LKI_FREE, row / 32, ev)?;
        } else {
            let refs = prior.get(REFS_AT..).and_then(|b| b.first_chunk::<1>());
            let refs = refs.ok_or(lki_full(1))?;
            let off = Lki::SIZE * row + REFS_AT;
            self.save_row::<{ region::LKI }, _>(target::LKI_REFS, off, refs, ev)?;
        }
        Ok(())
    }

    /// LKI row `row` when it is in use (D17), else none.
    pub(in crate::event::emit) fn lki_used(&self, row: usize) -> Option<&Lki> {
        self.lki.get(row).filter(|_| !is_free(self.lki_free, row))
    }

    /// Plans the spill entry a fresh row carrying facts word `facts` takes
    /// (D-ARCH1), journalled with the row by [`Self::spill_reserve`].
    pub(in crate::event::emit) fn spills_save(
        &mut self,
        s: &mut Spills,
        plan: Option<(usize, bool)>,
        facts: Option<u64>,
        ev: u16,
    ) -> Result<(), EmitError> {
        if plan.is_some_and(|(_, fresh)| fresh)
            && (s.ncells != 0
                || s.nspell != 0
                || s.natt != 0
                || s.nblk != 0
                || facts.is_some_and(|w| w != 0))
        {
            self.spill_reserve(s, super::spill::entries_for(facts, s), ev)?;
        }
        Ok(())
    }

    /// Adds `refs` holders to row `row`: a free row takes image `b` and, with
    /// a nonzero facts word, one entry of the store's spill pool, which the
    /// row's copied entry then names (D-ARCH1); [`Self::spills_save`] planned
    /// it.
    pub(in crate::event::emit) fn lki_hold(
        &mut self,
        row: usize,
        fresh: bool,
        b: &[u8; Lki::SIZE],
        refs: u8,
        facts: Option<u64>,
        s: &mut Spills,
    ) {
        if !fresh {
            if let Some(x) = self.lki.get_mut(row) {
                x.refs = x.refs.saturating_add(refs);
            }
            return;
        }
        let mut rec = lki_from_bytes(b);
        rec.refs = refs;
        // The copied entry's `spill` field names the store's pool, never a
        // derived id (lki.toml): one entry for a nonzero facts word, else none.
        let at = core::mem::offset_of!(ChEntry, spill);
        let id = facts
            .filter(|&w| w != 0)
            .map_or(END, |w| self.lki_spill_take(s, w));
        let id = if s.ncells == 0 {
            id
        } else {
            self.lki_spill_take_cells(s, id)
        };
        let id = if s.natt == 0 {
            id
        } else {
            self.lki_spill_take_attached(s, id)
        };
        let id = if s.nblk == 0 {
            id
        } else {
            self.lki_spill_take_blocking(s, id)
        };
        let id = if s.nspell == 0 {
            id
        } else {
            self.lki_spill_take_spell(s, id)
        };
        let head = if id == END { 0 } else { id + 1 };
        if let Some(dst) = rec.chars_copy.get_mut(at..at + 2) {
            dst.copy_from_slice(&head.to_le_bytes());
        }
        // The copied `granted` count names a chain of the derived pool, and an
        // LKI row never points into `derived` (D17): an LKI copy claims no
        // grants until D-LKI3 copies the chain itself.
        if let Some(dst) = rec
            .chars_copy
            .get_mut(core::mem::offset_of!(ChEntry, granted))
        {
            *dst = 0;
        }
        self.set_bit(region::LKI, target::LKI_FREE, row, false);
        if let Some(x) = self.lki.get_mut(row) {
            *x = rec;
        }
        self.patch_hold_put(patch::lki_patch(&rec.chars_copy));
    }

    /// Patch id that freeing LKI row `row` by `n` refs will release (`0` if kept or none).
    #[inline(always)]
    pub(super) fn lki_patch_drop(&self, row: u16, n: u8) -> u8 {
        if row == NO_LKI {
            return 0;
        }
        // Most rows hold no patch: test the image's patch byte first.
        match self.lki.get(row as usize) {
            Some(prior)
                if patch::lki_patch(&prior.chars_copy) != 0
                    && prior.refs <= n
                    && !is_free(self.lki_free, row as usize) =>
            {
                patch::lki_patch(&prior.chars_copy)
            }
            _ => 0,
        }
    }

    /// Journals what [`Self::lki_release_put`] writes for row `row`: the
    /// `refs` byte alone while it keeps a holder, the whole row and its free
    /// word when the last one goes and the row is zeroed (#391).
    pub(super) fn lki_release_save(&mut self, row: u16, n: u8, ev: u16) -> Result<(), EmitError> {
        let k = row as usize;
        if row == NO_LKI || is_free(self.lki_free, k) {
            return Ok(());
        }
        let Some(prior) = self.lki.get(k).copied() else {
            return Ok(());
        };
        let b = lki_to_bytes(&prior);
        if prior.refs > n {
            let refs = b.get(REFS_AT..).and_then(|b| b.first_chunk::<1>());
            let refs = refs.ok_or(lki_full(1))?;
            let off = Lki::SIZE * k + REFS_AT;
            self.save_row::<{ region::LKI }, _>(target::LKI_REFS, off, refs, ev)?;
        } else {
            self.save_row::<{ region::LKI }, _>(target::LKI, Lki::SIZE * k, &b, ev)?;
            self.free_word::<{ region::LKI }>(target::LKI_FREE, k / 32, ev)?;
            if let Some(rows) = self.image_rows_of(&prior) {
                self.image_rows_free_save(rows, ev)?;
            }
            self.lki_spill_free_save(k, ev)?;
        }
        Ok(())
    }

    /// The LKI rows an ability object at `si` holds (D17): its source's
    /// (`cast_flags` low bits, [`NO_LKI`] when none) and, on a triggered
    /// ability, its subject's (`cast_x`; a player subject rides in the facts
    /// word's `REF_SEAT`, D-ARCH1, and leaves `cast_x` 0). An activated ability's `cast_x` is its X (CR 107.3), never a
    /// row; in the subject's place it holds the row of the object its cost
    /// tapped (`pile` bits 0 to 12, row + 1; CR 608.2h, 602.2b). A spell holds
    /// none.
    #[inline]
    pub(in crate::event::emit) fn ability_lki(&self, si: usize) -> [u16; 2] {
        match self.slots.get(si) {
            Some(s) if s.stack_source != 0 => {
                let sub = if s.cast_flags & ACTIVATED != 0 {
                    lki_row(s.pile & LKI_MASK)
                } else {
                    lki_row(s.cast_x)
                };
                [sub, lki_row(s.cast_flags & LKI_MASK)]
            }
            _ => [NO_LKI; 2],
        }
    }

    /// Journals what [`Self::ability_lki_put`] writes for `rows`, plus any
    /// patch held by the ability slot's `base` (`pop_patch`).
    pub(in crate::event::emit) fn ability_lki_save(
        &mut self,
        rows: [u16; 2],
        pop_patch: u8,
        ev: u16,
    ) -> Result<(), EmitError> {
        let [a, b] = rows;
        let (p0, p1) = if a == b {
            (self.lki_patch_drop(a, 2), 0)
        } else {
            (self.lki_patch_drop(a, 1), self.lki_patch_drop(b, 1))
        };
        self.patch_drops_save(&[pop_patch, p0, p1], K::PopStack, ev)?;
        if a == b {
            return self.lki_release_save(a, 2, ev);
        }
        self.lki_release_save(a, 1, ev)?;
        self.lki_release_save(b, 1, ev)
    }

    /// Drops the references an ability object held (`PopStack`, D17).
    pub(in crate::event::emit) fn ability_lki_put(&mut self, rows: [u16; 2]) {
        let [a, b] = rows;
        if a == b {
            self.lki_release_put(a, 2);
        } else {
            self.lki_release_put(a, 1);
            self.lki_release_put(b, 1);
        }
    }

    /// Drops `n` holders of LKI row `row`; the last frees it (D17).
    pub(super) fn lki_release_put(&mut self, row: u16, n: u8) {
        let k = row as usize;
        if row == NO_LKI || is_free(self.lki_free, k) {
            return;
        }
        let Some(prior) = self.lki.get(k).copied() else {
            return;
        };
        if prior.refs <= n {
            let held = self.image_rows_of(&prior);
            self.set_bit(region::LKI, target::LKI_FREE, k, true);
            self.lki_spill_free_put(k);
            if let Some(x) = self.lki.get_mut(k) {
                *x = Lki::ZERO;
            }
            self.patch_drop_put(patch::lki_patch(&prior.chars_copy));
            if let Some(rows) = held {
                self.ability_lki_put(rows);
            }
        } else if let Some(x) = self.lki.get_mut(k) {
            x.refs -= n;
        }
    }

    /// `PendingLki` (CR 603.3, 608.2h, 702.33d): captures a source LKI image
    /// (36-word staged payload at `ev.a`) onto a live pending trigger row
    /// (`ev.c`) whose `source_lki` is `NO_LKI` when its source leaves its zone
    /// before `TriggerPut`. With cause bit [`pending_lki::FACTS`] the image is
    /// followed by the source's facts word, 4 words (D-ARCH1).
    pub(in crate::event::emit) fn fold_pending_lki(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let row = ev.c() as usize;
        if row >= self.pending.len() || is_free(self.pending_free, row) {
            return Err(EmitError::Stale(ev.c()));
        }
        let mut p = self
            .pending
            .get(row)
            .copied()
            .ok_or(EmitError::Stale(ev.c()))?;
        let bad = EmitError::BadOperand(K::PendingLki);
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let img = words_to_bytes::<{ Lki::SIZE }>(words).ok_or(bad)?;
        let facts = if ev.cause & pending_lki::FACTS != 0 {
            let w = words.get(LKI_WORDS..).ok_or(bad)?;
            Some(crate::facts::from_words(w).ok_or(bad)?)
        } else {
            None
        };
        if p.source_lki != NO_LKI {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let (lki_row, fresh) = self.lki_find(&img, None).ok_or(lki_full(1))?;
        // Journal everything first (all or nothing).
        let mut spills = Spills::EMPTY;
        if fresh {
            let old = lki_from_bytes(&img).old;
            self.spills_counters(&mut spills, old)?;
            self.spills_attached(&mut spills, old)?;
            self.spills_blocking(&mut spills, old, ev.cause & pending_lki::FOUGHT != 0);
        }
        self.spills_save(&mut spills, Some((lki_row, fresh)), facts, ev.batch)?;
        let obj = lki_from_bytes(&img).old;
        let hit = self.attacked_now((lki_row, fresh), (ev, pending_lki::ATTACKED), obj)?;
        self.patch_hold_save(lki_img_patch_fresh(fresh, &img), K::PendingLki, ev.batch)?;
        self.lki_save(lki_row, fresh, ev.batch)?;
        self.save_row::<{ region::PENDING }, _>(
            target::PENDING,
            Pending::SIZE * row,
            &pending_to_bytes(&p),
            ev.batch,
        )?;
        // Then write.
        self.lki_hold(lki_row, fresh, &img, 1, facts, &mut spills);
        self.attacked_put(lki_row, hit);
        p.source_lki = lki_row as u16;
        if let Some(x) = self.pending.get_mut(row) {
            *x = p;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }

    /// `DelayedAdd` with [`delayed_add::SOURCE`] (CR 603.7d, 608.2h): the record in row `ev.c`
    /// takes the staged image as its source's last-known row, one reference that `DelayedEnd`
    /// gives back (D17). A record that names a row already is left as it is.
    #[cold]
    #[inline(never)]
    pub(super) fn fold_delayed_source(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::DelayedAdd);
        let row = ev.c() as usize;
        if row >= self.delayed.len() || is_free(self.delayed_free, row) {
            return Err(EmitError::Stale(ev.c()));
        }
        let mut rec = self.delayed.get(row).copied().ok_or(bad)?;
        let words = payload.get(ev.a as usize..).ok_or(bad)?;
        let img = words_to_bytes::<{ Lki::SIZE }>(words).ok_or(bad)?;
        let facts = if ev.cause & delayed_add::FACTS != 0 {
            let w = words.get(LKI_WORDS..).ok_or(bad)?;
            Some(crate::facts::from_words(w).ok_or(bad)?)
        } else {
            None
        };
        if rec.named_lki != NO_LKI {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let (lki_row, fresh) = self.lki_find(&img, None).ok_or(lki_full(1))?;
        // Journal everything first (all or nothing).
        let mut spills = Spills::EMPTY;
        if fresh {
            let old = lki_from_bytes(&img).old;
            self.spills_counters(&mut spills, old)?;
            self.spills_attached(&mut spills, old)?;
            // The row is shared: a trigger that asks what fought the object may find it made here.
            self.spills_blocking(&mut spills, old, true);
        }
        self.spills_save(&mut spills, Some((lki_row, fresh)), facts, ev.batch)?;
        self.patch_hold_save(lki_img_patch_fresh(fresh, &img), K::DelayedAdd, ev.batch)?;
        self.lki_save(lki_row, fresh, ev.batch)?;
        self.save_row::<{ region::PENDING }, _>(
            target::DELAYED,
            Delayed::SIZE * row,
            &delayed_to_bytes(&rec),
            ev.batch,
        )?;
        // Then write.
        self.lki_hold(lki_row, fresh, &img, 1, facts, &mut spills);
        rec.named_lki = lki_row as u16;
        if let Some(x) = self.delayed.get_mut(row) {
            *x = rec;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}
