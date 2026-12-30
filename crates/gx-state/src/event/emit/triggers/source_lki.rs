//! `SourceLki` fold (ordinal 93; CR 113.7a, 608.2h, 702.26b; D17): a stack ability
//! whose source has left its zone, or phased out, takes a reference on the source's `Lki` row,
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
//! With cause bit [`source_lki_cause::HOST`] it is the object the ability's source is, or
//! last was, attached to (CR 301.5, 303.4, 608.2h). Its row goes where a second row of
//! the ability goes: `pile` of an activated ability, `cast_x` of a triggered one with no
//! subject row. [`HOST_ROW`] in `pile` says that the second row is the host's
//! ([`ability_host_row`]).
//!
//! All validation and journal saves happen before the first store write.

use super::lki::{lki_ref, lki_row, staged_image};
use super::*;
use crate::event::push_ability::{ACTIVATED, LKI_MASK};

/// `SourceLki.cause` bits.
pub mod source_lki_cause {
    /// The image is followed by the departed source's facts word, 4 u16
    /// words (D-ARCH1); a payload without it reads as today.
    pub const FACTS: u8 = 1;
    /// The image is of the object the activated ability's cost named (its
    /// choice word 0), held in `pile` instead of `cast_flags`.
    pub const PAID: u8 = 2;
    /// The image is of the object the ability's source is or last was attached to.
    pub const HOST: u8 = 4;
    /// An ability of the departing object that waits reads what it is attacking: the row
    /// keeps it (CR 608.2h; `spill::attacking`).
    pub const ATTACKED: u8 = 8;
    /// Some ability of the game asks what blocked its source: the row keeps what blocked this one
    /// (CR 608.2h; `spill::attached`).
    pub const FOUGHT: u8 = 16;
    /// Some ability of the game counts stickers: the row keeps those of this object (CR 123.4, 608.2h).
    pub const STICKERS: u8 = 32;
}

/// `Slot.pile` bit of a stack ability whose second `Lki` row is its source's host's
/// (CR 608.2h), not the paid object's (`pile`) or the event subject's (`cast_x`).
pub const HOST_ROW: u16 = 0x2000;

/// The object the source of stack ability `s` is attached to, or was as it left
/// (its held row's `attached`; CR 301.5, 303.4, 608.2h); 0 for none.
#[must_use]
pub fn ability_source_host(slots: &[Slot], lki: &[Lki], s: &Slot) -> u32 {
    let src = ObjRef::from_u32(s.stack_source);
    if let Some(x) = crate::store::resolve(slots, src).and_then(|i| slots.get(usize::from(i))) {
        return x.attached;
    }
    usize::from(s.cast_flags & LKI_MASK)
        .checked_sub(1)
        .and_then(|row| lki.get(row))
        .filter(|l| l.old == s.stack_source)
        .map_or(0, |l| l.attached)
}

/// The `Lki` row stack ability `s` holds of its source's host, if it holds one
/// ([`HOST_ROW`]; CR 608.2h).
#[must_use]
pub fn ability_host_row(s: &Slot) -> Option<usize> {
    if s.stack_source == 0 || s.pile & HOST_ROW == 0 {
        return None;
    }
    let held = match s.cast_flags & ACTIVATED {
        0 => s.cast_x,
        _ => s.pile & LKI_MASK,
    };
    usize::from(held).checked_sub(1)
}

impl<B: MarkOps> Regions<'_, B> {
    /// `SourceLki` (CR 113.7a, 608.2h): the 36-word image at `ev.a` is the
    /// departure of stack ability `ev.b`'s source (`old`), which must match
    /// the ability's `stack_source` (CR 400.7: a new object has no relation
    /// to the old one). A holder that already has a row writes nothing, but for an image from when
    /// the object phased out, which this one takes the place of ([`image_renewed`]).
    pub(in crate::event::emit) fn fold_source_lki(
        &mut self,
        ev: &Event,
        payload: &[u16],
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::SourceLki);
        let si = self.live(ev.b)?;
        let paid = ev.cause & source_lki_cause::PAID != 0;
        let host = ev.cause & source_lki_cause::HOST != 0;
        let slot = self
            .slots
            .get(si)
            .filter(|s| s.zone == zone::stack(self.n) && (s.stack_source != 0 || paid))
            .filter(|s| !paid || (!host && (s.stack_source == 0 || s.cast_flags & ACTIVATED != 0)))
            .copied()
            .ok_or(bad)?;
        let (img, facts) =
            staged_image(payload, ev.a, ev.cause & source_lki_cause::FACTS != 0).ok_or(bad)?;
        // A triggered ability's second row goes in `cast_x`, its subject's place.
        let sub = host && slot.cast_flags & ACTIVATED == 0;
        let held = match (sub, paid || host) {
            (true, _) => slot.cast_x | slot.pile & LKI_MASK,
            (_, true) => slot.pile,
            _ => slot.cast_flags,
        };
        let named = if host {
            ability_source_host(self.slots, self.lki, &slot)
        } else if paid {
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
        let Some(was) = self.row_replaced(lki_row(held & LKI_MASK), named) else {
            return Ok((ObjRef::NONE, Touched::default()));
        };
        let (row, fresh) = self.departure_row(&img, named, facts)?;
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
            let asks = |bit: u8| ev.cause & bit != 0;
            self.spills_blocking(&mut spills, named, asks(source_lki_cause::FOUGHT));
            self.spills_stickers(&mut spills, named, asks(source_lki_cause::STICKERS));
        }
        self.spills_save(&mut spills, Some((row, fresh)), facts, ev.batch)?;
        let hit = self.attacked_now((row, fresh), (ev, source_lki_cause::ATTACKED), named)?;
        self.patch_hold_save(
            lki::lki_img_patch_fresh(fresh, &img),
            K::SourceLki,
            ev.batch,
        )?;
        self.lki_save(row, fresh, ev.batch)?;
        self.image_drop_save(was, K::SourceLki, ev.batch)?;
        if host || paid {
            self.save_slot(si, slot_at::PILE, 2, ev.batch)?;
        } else {
            self.save_slot(si, slot_at::CAST_FLAGS, 2, ev.batch)?;
        }
        if sub {
            self.save_slot(si, slot_at::CAST_X, 2, ev.batch)?;
        }
        // Then write.
        self.lki_hold(row, fresh, &img, 1, facts, &mut spills);
        self.attacked_put(row, hit);
        self.lki_release_put(was, 1);
        if let Some(x) = self.slots.get_mut(si) {
            let f = match (sub, paid || host) {
                (true, _) => &mut x.cast_x,
                (_, true) => &mut x.pile,
                _ => &mut x.cast_flags,
            };
            *f = (*f & !LKI_MASK) | (lki_ref(row as u16) & LKI_MASK);
            if host {
                x.pile |= HOST_ROW;
            }
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}
