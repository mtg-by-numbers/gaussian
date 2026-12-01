//! `gx-core::exec` ADD_TURN, ADD_STEP, SKIP_NEXT, END_TURN, END_COMBAT, ENTER_ATTACKING, REMOVE_FROM_COMBAT (CR 500, 506, 614.10): the turns lane's family. Built here: `ADD_TURN`,
//! `ADD_STEP`, `SKIP_NEXT`, `ENTER_ATTACKING` and `REMOVE_FROM_COMBAT`; the
//! turn-ending ops (`END_TURN`, `END_COMBAT`) still end the routine
//! [`ExecError::Unsupported`]. The router (`route.rs`) is seams-owned and
//! never edited.
//!
//! - `ADD_TURN seat` queues an extra turn (CR 500.7; the plan keeps the newest
//!   first).
//! - `ADD_STEP #id|follows<<8, seat` adds a step or phase after (or, with the
//!   step it follows, before) a plan entry (CR 500.8 to 500.10); when `seat` is
//!   not the active seat nothing is added (CR 500.10a).
//! - `SKIP_NEXT seat, #bit` sets the seat's skip bit (CR 500.11; `control::turn::skip`).
//! - `ENTER_ATTACKING creature, target` puts a creature onto the attack
//!   without declaring it (CR 506.3, 508.4): an entered `DeclareAttacker` row
//!   no attack trigger sees. A creature that cannot attack that target
//!   stays out of combat (506.3a to 506.3f, 508.4a).
//! - `REMOVE_FROM_COMBAT creature` takes a combatant out (CR 506.4).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none; it runs only for these ops, and today that stops the routine.

use gx_prog::op::{Arg, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, SEAT_LIMIT, live, seats};
use super::At;
use crate::control::combat::ty;
use crate::control::step::{PHASE, id};
use crate::control::turn::skip;

/// The seat header's `left` mask byte (13-seat-header.toml).
const LEFT_AT: usize = 4;
/// `DeclareAttacker` flag: put onto the attack, not declared (CR 508.4).
const ENTERED: u8 = 1;

/// Whether `x` names a step (`UNTAP..=CLEANUP`) or a phase (`PHASE | 0..=4`).
fn plan_id(x: u32) -> bool {
    x <= u32::from(id::CLEANUP)
        || (x <= 0xff && x & u32::from(PHASE) != 0 && x & u32::from(!PHASE) <= 4)
}

/// What a battlefield slot is to `ENTER_ATTACKING`: its zone, status, controller and types.
struct Look {
    on_battlefield: bool,
    status: u16,
    controller: u8,
    types: u16,
}

impl Exec<'_> {
    /// Runs one of ADD_TURN, ADD_STEP, SKIP_NEXT, END_TURN, END_COMBAT, ENTER_ATTACKING, REMOVE_FROM_COMBAT (CR 500, 506, 614.10).
    pub(super) fn turns_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // `J` is the journal the lane's `emit` calls name.
        let _ = (log, chance, core::marker::PhantomData::<J>);
        match at.ins.op {
            Opcode::AddTurn => self.add_turn(g, at),
            Opcode::AddStep => self.add_step(g, at),
            Opcode::SkipNext => self.skip_next(g, at),
            Opcode::RemoveFromCombat => self.remove_from_combat(g, at),
            Opcode::EnterAttacking => self.enter_attacking(g, d, at),
            Opcode::EndCombat => {
                // CR 725.2g: ending the combat phase at a time that is not a combat phase
                // does nothing. The phase's own ending (725.2a to 725.2f) needs the
                // `Priority` frame to pop, which `control::priority` does not offer yet.
                let cursor = g.regions().turn_plan.cursor;
                if (id::BEGIN_COMBAT..=id::END_COMBAT).contains(&cursor) {
                    return Err(ExecError::Unsupported(at.ins.op));
                }
                Ok(())
            }
            op => Err(ExecError::Unsupported(op)),
        }
    }

    /// `ADD_TURN seat` (CR 500.7).
    fn add_turn<G: EmitStore>(&mut self, g: &mut G, at: &At<'_, '_>) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let Some(s) = self.val(at.routine, at.ins.args[0], pc, op)? else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        self.stage(Event::new(K::AddTurn, 0).with_seat(s), pc)
    }

    /// `ADD_STEP #id|follows<<8, seat` (CR 500.8 to 500.10a).
    fn add_step<G: EmitStore>(&mut self, g: &mut G, at: &At<'_, '_>) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let Arg::Imm(w) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        let (step, after) = (u32::from(w & 0xff), u32::from(w >> 8));
        if !plan_id(step) || !plan_id(after) {
            return Err(ExecError::Operand { pc, op });
        }
        let Some(s) = self.val(at.routine, b, pc, op)? else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        // CR 500.10a: "you get" a step on another seat's turn adds nothing.
        if g.regions().turn_plan.active != s {
            return Ok(());
        }
        self.stage(Event::new(K::AddStep, 0).with_c(step | after << 8), pc)
    }

    /// `SKIP_NEXT seat, #bit` (CR 500.11).
    fn skip_next<G: EmitStore>(&mut self, g: &mut G, at: &At<'_, '_>) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let Some(s) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        match b {
            Arg::Imm(bit) if bit <= u16::from(skip::TURN) => self.stage(
                Event::new(K::SkipNext, 0)
                    .with_seat(s)
                    .with_c(u32::from(bit)),
                pc,
            ),
            _ => Err(ExecError::Operand { pc, op }),
        }
    }

    /// `REMOVE_FROM_COMBAT obj` (CR 506.4).
    fn remove_from_combat<G: EmitStore>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let Some(o) = self.val(at.routine, at.ins.args[0], pc, op)? else {
            return Ok(());
        };
        let Some(si) = live(g, o) else { return Ok(()) };
        // Only a combatant leaves combat: an attacker, a blocker or an attacked
        // planeswalker or battle (a row of the combat region).
        let slot = si as u16;
        let in_combat = g
            .regions()
            .combatants
            .iter()
            .any(|c| c.obj != 0 && ObjRef::from_u32(c.obj).slot == slot);
        if in_combat {
            self.stage(Event::new(K::RemoveFromCombat, 0).with_a(o), pc)?;
        }
        Ok(())
    }

    /// The zone, status, controller and card types of slot `si`.
    fn look<G: EmitStore + Source>(&mut self, g: &mut G, d: &mut G::Derived, si: usize) -> Look
    where
        G::Derived: Buffer,
    {
        let _ = self.work.derive.pull(&*g, d, ViewId::Chars);
        let n = g.regions().n;
        let (zn, status) = g
            .regions()
            .slots
            .get(si)
            .map_or((u8::MAX, 0), |s| (s.zone, s.status));
        let e = gx_view::chars::get(&d.view(), si);
        Look {
            on_battlefield: zn == zone::battlefield(n),
            status,
            controller: e.as_ref().map_or(u8::MAX, |e| e.controller()),
            types: e.as_ref().map_or(0, gx_view::chars::types),
        }
    }

    /// Whether target `t` of `ENTER_ATTACKING` can be attacked by seat `active` (CR 506.3c,
    /// 508.4a): a seat in the game, or a planeswalker or battle a defending seat controls.
    fn attackable<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        t: u32,
        active: u8,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let n = seats(g);
        let left = g.regions().seat_fields.get(LEFT_AT).copied().unwrap_or(0);
        let defending =
            |seat: u32| seat != u32::from(active) && (seat as usize) < n && left & (1 << seat) == 0;
        if t < SEAT_LIMIT {
            return defending(t);
        }
        let Some(ti) = live(g, t) else { return false };
        let l = self.look(g, d, ti);
        l.on_battlefield
            && l.types & (ty::PLANESWALKER | ty::BATTLE) != 0
            && defending(u32::from(l.controller))
    }

    /// `ENTER_ATTACKING creature, target` (CR 506.3, 508.4).
    fn enter_attacking<G: EmitStore + Source>(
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
        let (Some(o), Some(t)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(());
        };
        let Some(si) = live(g, o) else { return Ok(()) };
        let active = g.regions().turn_plan.active;
        let l = self.look(g, d, si);
        // CR 506.3, 506.3a, 506.3b, 506.3f: a creature (and no battle) under the attacking
        // seat's control; anything else enters but never attacks.
        let fit = l.on_battlefield
            && l.status & (status::ATTACKING | status::BLOCKING) == 0
            && l.types & ty::CREATURE != 0
            && l.types & ty::BATTLE == 0
            && l.controller == active;
        if fit && self.attackable(g, d, t, active) {
            self.stage(
                Event::new(K::DeclareAttacker, 0)
                    .with_a(o)
                    .with_b(t)
                    .with_seat(active)
                    .with_flags(ENTERED),
                pc,
            )?;
        }
        Ok(())
    }
}
