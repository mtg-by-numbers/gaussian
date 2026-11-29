//! Status, damage, life, designation, seat and tally folds.

use super::*;

impl Regions<'_> {
    // ------------------------------------------------ status, damage, life

    pub(super) fn fold_tap(
        &mut self,
        ev: &Event,
        tap: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        let st = &mut self.slots[si].status;
        if tap {
            *st |= status::TAPPED;
        } else {
            *st &= !status::TAPPED;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    pub(super) fn fold_damage(
        &mut self,
        ev: &Event,
        mark: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        self.save_slot(si, slot_at::STATUS, 4, ev.batch)?;
        let s = &mut self.slots[si];
        if mark {
            let n = ev.c().min(u16::MAX as u32) as u16;
            s.damage = s.damage.saturating_add(n);
            if ev.flags() & 1 != 0 {
                s.status |= status::DEATHTOUCHED;
            }
        } else {
            s.damage = 0;
            s.status &= !status::DEATHTOUCHED;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    pub(super) fn fold_life(
        &mut self,
        ev: &Event,
        gain: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = if gain { K::GainLife } else { K::LoseLife };
        let s = self.seat(ev, k)?;
        let n = ev.b.min(i32::MAX as u32) as i32;
        let id = if gain {
            tally::LIFE_GAINED
        } else {
            tally::LIFE_LOST
        };
        self.save_seat(s, seat_at::LIFE, 4, ev.batch)?;
        self.save_tally(s, id, ev.batch)?;
        let life = &mut self.seats[s].life;
        *life = if gain {
            life.saturating_add(n)
        } else {
            life.saturating_sub(n)
        };
        let t = &mut self.history[s][id];
        *t = t.saturating_add(ev.b.min(u16::MAX as u32) as u16);
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }
}
