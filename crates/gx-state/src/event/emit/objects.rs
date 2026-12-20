//! Status, damage, life, designation, seat and tally folds.

use super::*;

use crate::event::verify::is_damaged;

impl<B: MarkOps> Regions<'_, B> {
    /// The header's `damaged` once a slot goes from damaged `was` to `now`
    /// (CR 514.2, 702.2b; D-P3), journalled first when it changes. A lost
    /// count would skip a needed `ClearDamage`, so it never saturates: an
    /// overflow or underflow refuses the fold `k` before any write.
    pub(super) fn damaged_after(
        &mut self,
        was: bool,
        now: bool,
        k: K,
        ev: u16,
    ) -> Result<u16, EmitError> {
        let n = self.header.damaged;
        let v = match (was, now) {
            (false, true) => n.checked_add(1),
            (true, false) => n.checked_sub(1),
            _ => return Ok(n),
        };
        let v = v.ok_or(EmitError::BadOperand(k))?;
        self.save_header(header_at::DAMAGED, 2, ev)?;
        Ok(v)
    }

    // ------------------------------------------------ status, damage, life

    #[inline]
    pub(super) fn fold_tap(
        &mut self,
        ev: &Event,
        tap: bool,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        let st = &mut self.slots.get_mut(si).ok_or(EmitError::Stale(ev.a))?.status;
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
        let old = *self.slots.get(si).ok_or(EmitError::Stale(ev.a))?;
        let mut s = old;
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
        let k = if mark { K::MarkDamage } else { K::ClearDamage };
        let (was, now) = (is_damaged(&old, self.n), is_damaged(&s, self.n));
        let n = self.damaged_after(was, now, k, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 4, ev.batch)?;
        if let Some(x) = self.slots.get_mut(si) {
            (x.damage, x.status) = (s.damage, s.status);
        }
        self.header.damaged = n;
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
        let old = self.slots.get(si).copied().ok_or(EmitError::Stale(ev.a))?;
        let mut s = old;
        s.status &= !status::DEATHTOUCHED;
        let k = K::DeathtouchSeen;
        let (was, now) = (is_damaged(&old, self.n), is_damaged(&s, self.n));
        let n = self.damaged_after(was, now, k, ev.batch)?;
        self.save_slot(si, slot_at::STATUS, 4, ev.batch)?;
        if let Some(x) = self.slots.get_mut(si) {
            x.status = s.status;
        }
        self.header.damaged = n;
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
        let life = &mut self.seats.get_mut(s).ok_or(EmitError::BadOperand(k))?.life;
        *life = if gain {
            life.saturating_add(n)
        } else {
            life.saturating_sub(n)
        };
        if let Some(t) = self.history.get_mut(s).and_then(|h| h.get_mut(id)) {
            *t = t.saturating_add(ev.b.min(u16::MAX as u32) as u16);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                seats: 1 << s,
                ..Touched::default()
            },
        ))
    }

    /// Adds the occurrence's amount to `victim`'s `DAMAGE_TAKEN` (CR 120.3a).
    fn tally_damage(&mut self, victim: usize, ev: &Event) -> Result<(), EmitError> {
        if ev.c() == 0 {
            return Ok(());
        }
        self.save_tally(victim, tally::DAMAGE_TAKEN, ev.batch)?;
        if let Some(t) = self
            .history
            .get_mut(victim)
            .and_then(|h| h.get_mut(tally::DAMAGE_TAKEN))
        {
            *t = t.saturating_add(ev.c().min(u16::MAX as u32) as u16);
        }
        Ok(())
    }

    /// `DamageDealt` (CR 120.9, 120.10, 903.10a): the occurrence of `c` damage from
    /// source `a` to recipient `b`, a seat (`b` < N) or an object. Damage a
    /// commander deals to a player adds to that player's commander damage
    /// from it (CR 903.10a), a u8 that saturates; any other occurrence
    /// writes nothing and is a row for triggers to read.
    pub(super) fn damage_dealt_body(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::DamageDealt;
        let n = self.n;
        let victim = ev.b as usize;
        if victim >= n {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        // CR 120.3a: damage dealt to a player is that seat's this-turn tally,
        // written once the rest of the fold can no longer fail.
        let seen = Touched {
            seats: if ev.c() > 0 { 1 << victim } else { 0 },
            ..Touched::default()
        };
        // Only combat damage counts toward 903.10a (`flags` bit 0, combat).
        // Any other occurrence reads nothing of its source, which may have
        // left (CR 608.2h, 120.3): its row is all triggers need.
        if ev.c() == 0 || ev.flags() & DEALT_COMBAT == 0 {
            self.tally_damage(victim, ev)?;
            return Ok((ObjRef::NONE, seen));
        }
        let si = self.live(ev.a)?;
        let src = self.slots.get(si).ok_or(EmitError::BadOperand(k))?;
        let (cmdr, owner) = (src.cmdr & 3, src.owner() as usize);
        if cmdr == 0 {
            self.tally_damage(victim, ev)?;
            return Ok((ObjRef::NONE, seen));
        }
        // Two commander cells per owner (CR 903.10a; 13 "Data"): a third
        // index would write the next seat's cell.
        if owner >= n || cmdr > 2 {
            return Err(EmitError::BadOperand(k));
        }
        let mut at = victim * 2 * n + 2 * owner + (cmdr as usize - 1);
        // Engine point (CR 903.10a): an owner's commanders share one cell.
        if crate::mutant::on("commander-damage-summed") {
            at = victim * 2 * n + 2 * owner;
        }
        let before = *self.cmd_damage.get(at).ok_or(EmitError::BadOperand(k))?;
        self.save::<{ region::POOLS }>(pool::CMD_DAMAGE, at, &[before], ev.batch)?;
        let add = ev.c().min(u8::MAX as u32) as u8;
        self.tally_damage(victim, ev)?;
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

/// `DamageDealt` `flags` bit 1: the damage can't be prevented (CR 615.12), so
/// an applicable prevention effect applies but prevents none of it.
pub const DEALT_UNPREVENTABLE: u8 = 2;
