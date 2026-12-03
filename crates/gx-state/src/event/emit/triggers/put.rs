//! `TriggerPut` fold and its cause constants (`08-triggers.md` "Placement",
//! "LKI held on the stack", "Event words"; CR 603.3, 603.3d, D17).

use super::lki::{SUBJECT_SEAT, lki_ref};
use super::*;
use crate::event::push_ability::{ACTIVATED, LKI_MASK};

/// Put on the stack (CR 603.3).
pub const PUT: u8 = 0;
/// Removed unplaced (CR 603.3d, 725.1a, 800.4d).
pub const DROP: u8 = 1;

impl<B: MarkOps> Regions<'_, B> {
    /// `TriggerPut` (CR 603.3, 603.3d).
    pub(in crate::event::emit) fn fold_trigger_put(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let bad = EmitError::BadOperand(K::TriggerPut);
        let row = ev.c() as usize;
        if row >= self.pending.len() || is_free(self.pending_free, row) || ev.cause > DROP {
            return Err(bad);
        }
        let p = self.pending.get(row).copied().ok_or(bad)?;
        self.save_row::<{ region::PENDING }>(
            target::PENDING,
            Pending::SIZE * row,
            &pending_to_bytes(&p),
            ev.batch,
        )?;
        self.free_word::<{ region::PENDING }>(target::PENDING_FREE, row / 32, ev.batch)?;
        // A put that names its new stack object (`a`) hands the row's LKI
        // references to it (D17, CR 608.2h); `PopStack` releases them.
        let held = if ev.cause == PUT && ev.a != 0 {
            let si = self.live(ev.a)?;
            // An activated ability's object holds no LKI references (D17).
            // One that already holds LKI, or names a player (`SUBJECT_SEAT`,
            // its `cast_x` a seat, D-M5), or that a first put already filled
            // from a batch trigger (`choice_at`, CR 603.2c) or an amount-only
            // one (`counters_1`, "Event words", 08) was put once.
            if self.ability_lki(si) != [NO_LKI; 2]
                || self.slots.get(si).is_none_or(|x| {
                    x.stack_source == 0
                        || x.cast_flags & (ACTIVATED | SUBJECT_SEAT) != 0
                        || x.choice_at != 0
                        || x.counters_1 != 0
                })
            {
                return Err(bad);
            }
            self.save_slot(si, slot_at::CAST_X, 2, ev.batch)?;
            self.save_slot(si, slot_at::CAST_FLAGS, 2, ev.batch)?;
            if p.amount != 0 {
                self.save_slot(si, slot_at::COUNTERS_1, 4, ev.batch)?;
            }
            Some(si)
        } else {
            None
        };
        // Each LKI field holds one reference, the same row twice included.
        let group_plan = if p.group_at != 0 {
            Some(self.trigger_put_group_save(&p, held, ev.batch)?)
        } else {
            None
        };
        let two = p.source_lki != p.subject_lki;
        let n = if two { 1 } else { 2 };
        if held.is_none() && group_plan.is_none() {
            self.lki_release_save(p.subject_lki, n, ev.batch)?;
            if two {
                self.lki_release_save(p.source_lki, 1, ev.batch)?;
            }
        }
        let drop = p.flags & pflag::STATE != 0 && ev.cause == DROP;
        let mark = if drop {
            self.mark_save(p.source, p.ability, false, ev.batch)?
        } else {
            None
        };
        if let Some(x) = held.and_then(|si| self.slots.get_mut(si)) {
            x.cast_x = lki_ref(p.subject_lki);
            x.cast_flags =
                (x.cast_flags & !(LKI_MASK | SUBJECT_SEAT)) | (lki_ref(p.source_lki) & LKI_MASK);
            if p.subject_lki == NO_LKI && p.reserve & 0xFF != 0 {
                x.cast_x = (p.reserve & 0xFF) - 1;
                x.cast_flags |= SUBJECT_SEAT;
            }
            // The event's amount rides in `counters[1]` bits 0 to 15 ("Event
            // words", 08): no counter is ever put on an ability (CR 122.1).
            if p.amount != 0 {
                x.counters_1 = u32::from(p.amount);
            }
        } else if group_plan.is_none() {
            self.lki_release_put(p.subject_lki, n);
            if two {
                self.lki_release_put(p.source_lki, 1);
            }
        }
        if let Some(gp) = group_plan {
            self.trigger_put_group_put(held, gp);
        }
        self.mark_put(mark, p.source, p.ability, false);
        self.set_bit(region::PENDING, target::PENDING_FREE, row, true);
        if let Some(x) = self.pending.get_mut(row) {
            *x = Pending::ZERO;
        }
        // The stack object's slot was written (its LKI references).
        Ok((
            ObjRef::NONE,
            Touched {
                slot: held.and_then(|s| u16::try_from(s).ok()),
                ..Touched::default()
            },
        ))
    }
}
