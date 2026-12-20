//! `gx-core::exec` `DEAL_DAMAGE_EXCESS` (CR 120.2, 120.4a): the part of the
//! amount up to the damaged creature's lethal damage goes to it, the rest to
//! its controller. The lethal part reads the damage already marked on the
//! recipient and the source's deathtouch (CR 702.2b), so a deathtouch
//! source's one point is lethal. Both rows are staged in the op's batch
//! (CR 120.9), so each meets prevention on its own (CR 120.4b).
//!
//! Cost: runs only when `DEAL_DAMAGE_EXCESS` executes; zero cost otherwise.

mod fight;

use gx_prog::op::{Ctx, Instr};
use gx_state::event::EmitStore;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, Opcode, Routine, SEAT_LIMIT, amount, derive_err, each, live};
use crate::control::combat::ty;

impl Exec<'_> {
    /// `DEAL_DAMAGE` (CR 120.3) and `DEAL_DAMAGE_EXCESS` (CR 120.4a): the
    /// operands, then one damage op or the excess split.
    pub(super) fn damage_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        // Dead operands skip the op (CR 608.2b).
        macro_rules! get {
            ($x:expr) => {
                match self.val(routine, $x, pc, op)? {
                    Some(x) => x,
                    None => return Ok(None),
                }
            };
        }
        match op {
            Opcode::DealDamage | Opcode::DealDamageUnpreventable => {
                let (mut src, to) = (get!(a), get!(b));
                if gx_state::mutant::on("damage-from-trigger-source") {
                    src = self.ctx_of(Ctx::Source);
                }
                let n = amount(get!(c)).min(0xFF_FFFF);
                // Engine point (CR 120.8): wrong, 0 damage is dealt as 1.
                let n = if gx_state::mutant::on("zero-damage-is-dealt")
                    && n == 0
                    && op == Opcode::DealDamage
                {
                    1
                } else {
                    n
                };
                let n = self.harmless(g, d, (op, src, n), pc)?;
                // Engine point (CR 614.7a): 0 damage is proposed, so a
                // replacement that adds to it has an event to replace.
                if n == 0 && !gx_state::mutant::on("zero-damage-proposed") {
                    return Ok(None); // CR 120.8: 0 damage is not dealt
                }
                self.deal_damage(g, [src, to, n], op == Opcode::DealDamageUnpreventable, pc)?;
            }
            Opcode::DealDamageExcess => {
                let [src, to, n] = [get!(a), get!(b), amount(get!(c)).min(0xFF_FFFF)];
                let n = self.harmless(g, d, (op, src, n), pc)?;
                self.excess_damage(g, d, [src, to, n], pc)?;
            }
            _ => return Err(ExecError::Operand { pc, op }),
        }
        Ok(None)
    }

    /// Engine point `noncreature-source-harmless` (CR 120.2): wrong, only a
    /// creature deals damage, so `DEAL_DAMAGE` and `DEAL_DAMAGE_EXCESS` from
    /// any other source deal 0. The source is read only on the wrong branch.
    #[inline(always)]
    fn harmless<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (op, src, n): (Opcode, u32, u32),
        pc: u16,
    ) -> Result<u32, ExecError>
    where
        G::Derived: Buffer,
    {
        if !gx_state::mutant::on("noncreature-source-harmless")
            || op == Opcode::DealDamageUnpreventable
        {
            return Ok(n);
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let creature = live(g, src)
            .and_then(|s| chars::get(&d.view(), s))
            .is_some_and(|e| chars::types(&e) & ty::CREATURE != 0);
        Ok(if creature { n } else { 0 })
    }

    /// `DEAL_DAMAGE_EXCESS` of `n` from `src` to `to`: `part = n.min(lethal)`
    /// is staged to `to`, the excess to its live controller (CR 120.4a).
    pub(super) fn excess_damage<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        [src, to, n]: [u32; 3],
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // The front emits objects only: neither operand is a seat.
        if src < SEAT_LIMIT || to < SEAT_LIMIT {
            return Err(ExecError::Operand {
                pc,
                op: Opcode::DealDamageExcess,
            });
        }
        if n == 0 {
            return Ok(());
        }
        let Some(si) = live(g, to) else {
            return Ok(());
        };
        let (bf, marked) = {
            let r = g.regions();
            let Some(s) = r.slots.get(si) else {
                return Ok(());
            };
            (zone::battlefield(r.n), s.damage)
        };
        // A permanent off the battlefield or phased out is dealt nothing
        // (CR 400.7, 702.26b), exactly as `act` would drop the row.
        if g.regions()
            .slots
            .get(si)
            .is_none_or(|s| s.zone != bf || s.status & status::PHASED_OUT != 0)
        {
            return Ok(());
        }
        let src_si = live(g, src);
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let (lethal, controller) = {
            let v = d.view();
            let Some(e) = chars::get(&v, si) else {
                return Ok(());
            };
            // CR 120.4a: only a creature has lethal damage; a creature with
            // toughness 0 or less is already dead and has none.
            let mut lethal = if chars::types(&e) & ty::CREATURE == 0 || e.toughness <= 0 {
                0
            } else {
                (i32::from(e.toughness) - i32::from(marked)).max(0) as u32
            };
            // CR 702.2b: one point of damage from a deathtouch source is
            // lethal, so the rest of the amount is excess.
            let dt = src_si
                .and_then(|s| chars::get(&v, s))
                .is_some_and(|s| chars::has(&s, chars::kw::DEATHTOUCH));
            if dt && lethal > 0 {
                lethal = lethal.min(1);
            }
            (lethal, e.controller())
        };
        let part = n.min(lethal);
        // Engine point (CR 120.4a): wrong, the controller is dealt the whole
        // amount, not the excess.
        let excess = if gx_state::mutant::on("excess-is-the-whole-amount") {
            n
        } else {
            n - part
        };
        if part > 0 {
            self.stage(super::damage(src, to, part, false), pc)?;
        }
        // CR 120.4a: a controller that has left the game is dealt nothing.
        if excess > 0 && !each::left(g, controller) {
            self.stage(super::damage(src, u32::from(controller), excess, false), pc)?;
        }
        Ok(())
    }
}

impl Exec<'_> {
    /// `DEAL_DAMAGE` of `n` (after CR 120.8) from `src` to `to`: one
    /// `DamageDealt` row (CR 120.4), staged in the op's batch or the open
    /// one (CR 120.9: damage dealt at once is one batch). `act` prevents or
    /// replaces it, drops it where it cannot be dealt (CR 120.1a, 400.7), and
    /// stages its results after it (CR 120.3; 07 "Damage"), so the row that
    /// is emitted reports what was really dealt. A stale object is nothing.
    pub(super) fn deal_damage<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        [src, to, n]: [u32; 3],
        unpreventable: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
        // CR 120.1, 120.2: only an object can be the source of damage, never a player.
        if src < SEAT_LIMIT {
            return Err(ExecError::Operand {
                pc,
                op: Opcode::DealDamage,
            });
        }
        // Engine point (CR 120.2b): the damage is dealt by the object it hits,
        // not by the one the spell or ability names.
        let src = if to >= SEAT_LIMIT && gx_state::mutant::on("damage-source-is-recipient") {
            to
        } else {
            src
        };
        if to < SEAT_LIMIT {
            Self::seat(g, to, pc, Opcode::DealDamage)?;
        } else if live(g, to).is_none() {
            return Ok(());
        }
        let row = if unpreventable {
            super::damage_unpreventable(src, to, n)
        } else {
            super::damage(src, to, n, false)
        };
        self.stage(row, pc)
    }
}
