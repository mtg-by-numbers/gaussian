//! Status, damage, life, designation, seat and tally folds.

use super::*;

impl<B: MarkOps> Regions<'_, B> {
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
        } else if ev.b == 0 || u32::from(s.damage) <= ev.b {
            // `b` 0 removes all marked damage (cleanup, 514.2); else `b` of
            // it (a partial removal, 02 `REMOVE_DAMAGE`).
            s.damage = 0;
            s.status &= !status::DEATHTOUCHED;
        } else {
            // Deathtouch marks that damage from a deathtouch source was dealt
            // (702.2b); it stays while any marked damage remains.
            s.damage -= ev.b as u16;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// `DeathtouchSeen` (CR 704.5h, 702.2b): the state-based check read the
    /// deathtouch mark; it clears the mark and leaves the marked damage, so
    /// the next check destroys only on damage a deathtouch source dealt since.
    pub(super) fn fold_deathtouch_seen(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        self.save_slot(si, slot_at::STATUS, 4, ev.batch)?;
        if let Some(s) = self.slots.get_mut(si) {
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

    /// `DamageDealt` (CR 120.9, 120.10, 903.10a): the occurrence of `c` damage from
    /// source `a` to recipient `b`, a seat (`b` < N) or an object. Damage a
    /// commander deals to a player adds to that player's commander damage
    /// from it (CR 903.10a), a u8 that saturates; any other occurrence
    /// writes nothing and is a row for triggers to read.
    pub(super) fn fold_damage_dealt(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::DamageDealt;
        let n = self.n;
        let victim = ev.b as usize;
        if victim >= n {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        // Only combat damage counts toward 903.10a (`flags` bit 0, combat).
        // Any other occurrence reads nothing of its source, which may have
        // left (CR 608.2h, 120.3; F4): its row is all triggers need.
        if ev.c() == 0 || ev.flags() & DEALT_COMBAT == 0 {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let si = self.live(ev.a)?;
        let src = self.slots.get(si).ok_or(EmitError::BadOperand(k))?;
        let (cmdr, owner) = (src.cmdr & 3, src.owner() as usize);
        if cmdr == 0 {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        // Two commander cells per owner (CR 903.10a; 13 "Data"): a third
        // index would write the next seat's cell (F21).
        if owner >= n || cmdr > 2 {
            return Err(EmitError::BadOperand(k));
        }
        let at = victim * 2 * n + 2 * owner + (cmdr as usize - 1);
        let before = *self.cmd_damage.get(at).ok_or(EmitError::BadOperand(k))?;
        self.save(region::POOLS, pool::CMD_DAMAGE, at, &[before], ev.batch)?;
        let add = ev.c().min(u8::MAX as u32) as u8;
        if let Some(cell) = self.cmd_damage.get_mut(at) {
            *cell = before.saturating_add(add);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << victim,
                ..Touched::default()
            },
        ))
    }
}

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2), the only damage
/// that counts as commander damage (903.10a).
pub const DEALT_COMBAT: u8 = 1;
