//! LKI rows held by reference count (D17, CR 608.2h): a pending row's
//! and, once `TriggerPut` hands them over, a triggered ability object's
//! (REVIEW-main-c078104 F14); `PopStack` releases the object's.

use super::*;
use crate::event::push_ability::{ACTIVATED, LKI_MASK};

/// An ability object's LKI field for row `r`: `r + 1`, 0 for none.
pub(super) fn lki_ref(r: u16) -> u16 {
    if r == NO_LKI { 0 } else { r.wrapping_add(1) }
}

/// The LKI row of an ability object's field `v` ([`lki_ref`]'s inverse).
fn lki_row(v: u16) -> u16 {
    v.checked_sub(1).unwrap_or(NO_LKI)
}

impl<B: MarkOps> Regions<'_, B> {
    /// Journals LKI row `row`, and for a free row its free word, before
    /// [`Self::lki_hold`].
    pub(in crate::event::emit) fn lki_save(
        &mut self,
        row: usize,
        fresh: bool,
        ev: u16,
    ) -> Result<(), EmitError> {
        let prior = self.lki.get(row).map(lki_to_bytes).ok_or(full(1))?;
        self.save_row(region::LKI, target::LKI, Lki::SIZE * row, &prior, ev)?;
        if fresh {
            self.free_word(region::LKI, target::LKI_FREE, row / 32, ev)?;
        }
        Ok(())
    }

    /// LKI row `row` when it is in use (D17), else none.
    pub(in crate::event::emit) fn lki_used(&self, row: usize) -> Option<&Lki> {
        self.lki.get(row).filter(|_| !is_free(self.lki_free, row))
    }

    /// Adds `refs` holders to row `row`: a free row takes image `b`.
    pub(in crate::event::emit) fn lki_hold(
        &mut self,
        row: usize,
        fresh: bool,
        b: &[u8; Lki::SIZE],
        refs: u8,
    ) {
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
    pub(super) fn lki_release_save(&mut self, row: u16, n: u8, ev: u16) -> Result<(), EmitError> {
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

    /// The LKI rows a triggered ability object at `si` holds (D17): its
    /// subject's (`cast_x`) and its source's (`cast_flags` low bits), each
    /// [`NO_LKI`] when none; an activated ability or a spell holds none.
    pub(in crate::event::emit) fn ability_lki(&self, si: usize) -> [u16; 2] {
        match self.slots.get(si) {
            Some(s) if s.stack_source != 0 && s.cast_flags & ACTIVATED == 0 => {
                [lki_row(s.cast_x), lki_row(s.cast_flags & LKI_MASK)]
            }
            _ => [NO_LKI; 2],
        }
    }

    /// Journals what [`Self::ability_lki_put`] writes for `rows`.
    pub(in crate::event::emit) fn ability_lki_save(
        &mut self,
        rows: [u16; 2],
        ev: u16,
    ) -> Result<(), EmitError> {
        let [a, b] = rows;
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
            self.set_bit(region::LKI, target::LKI_FREE, k, true);
            if let Some(x) = self.lki.get_mut(k) {
                *x = Lki::ZERO;
            }
        } else if let Some(x) = self.lki.get_mut(k) {
            x.refs -= n;
        }
    }
}
