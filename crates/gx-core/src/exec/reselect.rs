//! `gx-core::exec` `RESELECT` (CR 508.7, 802.2): a player chooses again
//! which player, planeswalker or battle an attacking creature attacks.
//!
//! - `RESELECT creature, only` offers the ability's controller, or the creature's own when
//!   `only` holds [`ITS_CONTROLLER`] (a creature put onto the battlefield attacking under
//!   another player, CR 508.4), of the player it attacks when `only` holds [`ITS_PLAYER`], the defenders of
//!   `control::combat::reselect` (an `OPTION` choice: `CHOOSE | i` is the
//!   `i`-th defender of that list) and stages one `ReselectAttack` row for the
//!   one picked. The creature stays attacking and is not considered to have
//!   attacked again (CR 508.7a): no `DeclareAttacker` row, no attack trigger;
//!   requirements, restrictions and costs of attacking are not checked (CR
//!   508.7b). An ability on the stack that keeps the creature's defending player (CR 508.5) keeps
//!   the new one from then on: one `Designate` for each. A creature that is not an attacking creature now (gone, phased out
//!   or removed from combat), no defender, or a pick of the defender it already
//!   attacks changes nothing (CR 608.2b). A single defender is taken without a
//!   choice (CR 101.3), unless `only` holds [`MAY`] and the creature attacks nothing any more.
//! - The pick lands in register [`ANSWER`], the last: the op saves what the
//!   register held across the suspension (`iter` and the low bits of `aux`) and
//!   puts it back when it resumes, so a routine's own register is untouched.
//!   A chooser that left before answering leaves the register 0: the first
//!   defender.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: runs only when `RESELECT` executes; zero cost otherwise.

use gx_prog::op::{Arg, Ctx, REGS};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::status;
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, SEAT_LIMIT, derive_err, live};
use super::At;
use crate::control::combat::{defended, reselect};

/// The register the option pick lands in.
const ANSWER: u8 = (REGS - 1) as u8;
/// `aux` bit: the op is waiting on its pick, and `aux` holds the saved register.
const ASKED: u32 = 1 << 31;
/// `aux` bit: the saved register was dead.
const WAS_DEAD: u32 = 1 << 30;
/// The saved register's high half is `aux`'s low sixteen bits, its low half `iter`.
const HIGH: u32 = 0xFFFF;
/// Bit of the second operand: the creature's controller chooses, not the ability's.
const ITS_CONTROLLER: u32 = 1 << 8;
/// Bit of the second operand: the one seat offered is the player the creature attacks now, or who controls the
/// planeswalker it attacks (CR 508.4). A token a replacement added has its player by that alone (614.1a).
const ITS_PLAYER: u32 = 1 << 9;
/// Bit of the second operand: they may leave a creature that attacks nothing any more as it is (CR 506.4c, 508.7),
/// the answer past the defenders. One that attacks something is left by choosing what it attacks.
const MAY: u32 = 1 << 10;

/// The one seat `RESELECT`'s second operand `only` offers the attacker `o`; `None`: every defender.
fn one_seat<G: EmitStore + ?Sized>(g: &mut G, o: u32, only: u32) -> Option<u8> {
    // Engine point (CR 508.4, 614.1a): wrong, every opponent is offered to a token made for one of them.
    if only & ITS_PLAYER != 0 && !gx_state::mutant::on("token-made-for-an-opponent-attacks-any") {
        return Some(defended::defending_of_source(g, o));
    }
    (only & 0xFF).checked_sub(1).map(|s| s as u8)
}

/// Whether the attacker's current target `now` is still a valid attacked defender (CR 506.4c, 800.4a).
fn still_attacked<G: EmitStore + ?Sized>(g: &mut G, now: u32) -> bool {
    if now < SEAT_LIMIT {
        !super::super::each::left(g, now as u8)
    } else {
        defended::is_attacked(&g.regions(), now)
    }
}

impl Exec<'_> {
    /// Restores [`ANSWER`] after returning from a defender choice and returns the chosen option.
    fn take_reselect_pick(&mut self) -> Option<u32> {
        if self.aux & ASKED == 0 {
            return None;
        }
        let pick = self.regs.r.get(usize::from(ANSWER)).copied().unwrap_or(0);
        let saved = (self.aux & HIGH) << 16 | u32::from(self.iter);
        let dead = self.aux & WAS_DEAD != 0;
        if let Some(r) = self.regs.r.get_mut(usize::from(ANSWER)) {
            *r = saved;
        }
        self.regs.dead = (self.regs.dead & !(1 << ANSWER)) | (u8::from(dead) << ANSWER);
        self.aux &= !(ASKED | WAS_DEAD | HIGH);
        self.iter = 0;
        Some(pick)
    }

    /// `RESELECT creature` (CR 508.7, 802.2).
    pub(super) fn reselect_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let pick = self.take_reselect_pick();
        let Some(o) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        // `b` is the one seat offered, plus one (0: every defender).
        let Some(only) = self.val(at.routine, b, pc, op)? else {
            return Ok(());
        };
        let (its, may) = (only & ITS_CONTROLLER != 0, only & MAY != 0);
        let Some(si) = live(g, o) else { return Ok(()) };
        let Some(now) = reselect::target_of(g, o) else {
            return Ok(());
        };
        let bf = gx_state::zone::battlefield(g.regions().n);
        let attacking = g.regions().slots.get(si).is_some_and(|s| {
            s.zone == bf && s.status & status::ATTACKING != 0 && s.status & status::PHASED_OUT == 0
        });
        if !attacking {
            return Ok(());
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        // Engine point (CR 508.7b): a creature that can't attack is not reselected.
        if gx_state::mutant::on("reselect-checks-restrictions")
            && gx_view::chars::get(&d.view(), si)
                .is_some_and(|e| e.flags & gx_view::chars::ch_flag::CANT_ATTACK != 0)
        {
            return Ok(());
        }
        let only = one_seat(g, o, only);
        let active = g.regions().turn_plan.active;
        let (total, _) = reselect::defenders(g, &*d, active, usize::MAX, only);
        let still = still_attacked(g, now);
        // Engine point (CR 508.7): wrong, it has to attack something again.
        let leave = may && !still && !gx_state::mutant::on("reselect-is-not-optional");
        let index = match pick {
            Some(i) => i as usize,
            None if total == 0 => return Ok(()),
            None if total == 1 && !leave => 0,
            None => {
                let its =
                    (its.then(|| g.regions().slots.get(si).map(|s| s.controller()))).flatten();
                return self.ask_defender(g, total + usize::from(leave), its, pc);
            }
        };
        let Some(def) = reselect::defenders(g, &*d, active, index, only).1 else {
            return Ok(());
        };
        if def.target == now && still {
            return Ok(());
        }
        let ev = Event::new(K::ReselectAttack, 0)
            .with_a(o)
            .with_b(def.target);
        let ev = if def.target < SEAT_LIMIT {
            ev
        } else {
            ev.with_c(u32::from(def.seat) + 1)
        };
        self.stage(ev, pc)?;
        self.rename_defender(g, o, def.seat, pc)
    }

    /// CR 508.5, 508.7a: `seat` is now the defending player of `attacker`, also for each ability on
    /// the stack that keeps one for it: stages one `Designate` for each.
    fn rename_defender<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        attacker: u32,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let mut i = 0;
        loop {
            let r = g.regions();
            let on = gx_state::zone::segment(r.order, r.zones, r.index, gx_state::zone::stack(r.n));
            let Some(&slot) = on.get(i) else {
                return Ok(());
            };
            i += 1;
            if let Some((o, a)) = defended::kept_for(g, slot)
                && a == attacker
            {
                self.stage(defended::keep(o, seat), pc)?;
            }
        }
    }

    /// Suspends on the choice among `total` defenders (`OPTION`) by the ability's controller
    /// or by seat `by`, saving the answer register's value.
    fn ask_defender<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        total: usize,
        by: Option<u8>,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = gx_prog::op::Opcode::Reselect;
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let max = u8::try_from(total).map_err(|_| ExecError::Operand { pc, op })?;
        let chooser = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0);
        let seat = Self::seat(g, by.map_or(chooser, u32::from), pc, op)?;
        let i = usize::from(ANSWER);
        let saved = self.regs.r.get(i).copied().unwrap_or(0);
        let dead = self.regs.dead & (1 << ANSWER) != 0;
        self.iter = (saved & 0xFFFF) as u16;
        self.aux = ASKED | if dead { WAS_DEAD } else { 0 } | (saved >> 16);
        self.set(Arg::Reg(ANSWER), 0);
        // Each defender listed can be attacked.
        Err(crate::exec::choice::option::one(pc, seat, (max, 0), ANSWER))
    }
}
