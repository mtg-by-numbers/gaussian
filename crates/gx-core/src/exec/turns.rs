//! `gx-core::exec` ADD_TURN, ADD_STEP, SKIP_NEXT, END_TURN, END_COMBAT,
//! ENTER_ATTACKING, REMOVE_FROM_COMBAT (CR 500, 506, 614.10, 725): the turns
//! lane's family. The router (`route.rs`) is seams-owned and never edited.
//!
//! - `ADD_TURN seat` queues an extra turn (CR 500.7; the plan keeps the newest
//!   first).
//! - `ADD_STEP #id|follows<<8, seat` adds a step or phase after (or, with the
//!   step it follows, before) a plan entry (CR 500.8 to 500.10); when `seat` is
//!   not the active seat nothing is added (CR 500.10a).
//! - `SKIP_NEXT seat, #bit` sets the seat's skip bit (CR 500.11; `control::turn::skip`).
//! - `END_TURN` drops pending triggers (725.1a), exiles the stack including the
//!   resolving object (725.1b), and marks the turn plan for `control::turn_end`
//!   to check SBAs (725.1c), leave combat and jump to cleanup (725.1d to 725.1f).
//! - `END_COMBAT` does nothing outside combat (725.2g); inside combat it drops
//!   pending triggers (725.2a), exiles the stack (725.2b), and marks the turn
//!   plan for `control::turn_end` to check SBAs (725.2c), end combat and jump
//!   to the next phase (725.2d to 725.2f).
//! - `ENTER_ATTACKING creature, target` puts a creature onto the attack
//!   without declaring it (CR 506.3, 508.4): an entered `DeclareAttacker` row
//!   no attack trigger sees. A creature that cannot attack that target
//!   stays out of combat (506.3a to 506.3f, 508.4a). With a third operand it names what the
//!   objects of the next batches attack as they enter (611.3c, `act::joins`).
//! - `REMOVE_FROM_COMBAT creature` takes a combatant out (CR 506.4).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: runs only when one of these ops executes; zero cost otherwise.

use gx_prog::op::{Arg, Opcode, next_attack};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, SEAT_LIMIT, derive_err, live, seats};
use super::At;
use crate::control::combat::ty;
use crate::control::step::{PHASE, id};
use crate::control::turn::{join_newest, skip};
use crate::control::turn_end;

/// Rows one flush stages at most: the trigger phase after it holds this many
/// (the replacement buffer, `replace::MAX_ROWS`, grew past it for #1994).
const FLUSH_ROWS: usize = 184;

/// The seat header's `left` mask byte (13-seat-header.toml).
const LEFT_AT: usize = 4;
/// `DeclareAttacker` flag: put onto the attack, not declared (CR 508.4).
const ENTERED: u8 = 1;

/// Whether `x` names a step (`UNTAP..=CLEANUP`) or a phase (`PHASE | 0..=4`).
fn plan_id(x: u32) -> bool {
    x <= u32::from(id::CLEANUP)
        || (x <= 0xff && x & u32::from(PHASE) != 0 && x & u32::from(!PHASE) <= 4)
}

/// What a battlefield slot is to `ENTER_ATTACKING`: its zone, status,
/// controller, protector and types.
struct Look {
    on_battlefield: bool,
    status: u16,
    controller: u8,
    protector: Option<u8>,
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
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = chance;
        match at.ins.op {
            Opcode::AddTurn => self.add_turn(g, at).map(|()| None),
            Opcode::AddStep => self.add_step(g, at).map(|()| None),
            Opcode::SkipNext => self.skip_next(g, at).map(|()| None),
            Opcode::RemoveFromCombat => self.remove_from_combat(g, at).map(|()| None),
            Opcode::EnterAttacking => self.enter_attacking(g, d, at).map(|()| None),
            Opcode::EndTurn => self.end_turn_or_combat::<J, L, G>(g, d, log, at, true),
            Opcode::EndCombat => self.end_turn_or_combat::<J, L, G>(g, d, log, at, false),
            op => Err(ExecError::Unsupported(op)),
        }
    }

    /// `END_TURN` (CR 725.1) or `END_COMBAT` (CR 725.2).
    fn end_turn_or_combat<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: &At<'_, '_>,
        end_turn: bool,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let pc = at.pc;
        // Engine points (CR 725.1, 725.2): wrong, the op does nothing and the
        // routine goes on.
        if end_turn && gx_state::mutant::on("end-turn-does-nothing")
            || !end_turn && gx_state::mutant::on("end-combat-does-nothing")
        {
            return Ok(None);
        }
        if !end_turn {
            // CR 725.2g: ending the combat phase outside a combat phase does nothing.
            // Engine point (CR 725.2g): wrong, outside combat it ends the
            // phase it is in, as inside combat.
            let cursor = g.regions().turn_plan.cursor;
            if !(id::BEGIN_COMBAT..=id::END_COMBAT).contains(&cursor)
                && !gx_state::mutant::on("end-combat-in-main-ends-it")
            {
                return Ok(None);
            }
        }
        self.need_flush(pc)?;
        // CR 725.1a, 725.2a: triggered abilities waiting to be put on the stack
        // cease to exist. Flushed first so triggers from exiling the stack
        // (725.1f, 725.2f) are not dropped. On a restart past an earlier exile
        // chunk (`self.iter > 0`), pending triggers were already dropped.
        // Engine points (CR 725.1a, 725.2a): wrong, they are kept.
        let keep = end_turn && gx_state::mutant::on("end-turn-keeps-waiting-triggers")
            || !end_turn && gx_state::mutant::on("end-combat-keeps-waiting-triggers");
        if self.iter == 0 && !keep {
            self.drop_pending::<J, L, G>(g, d, log, pc)?;
        }
        // CR 725.1b, 725.2b: exile every object on the stack (including the
        // resolving object) and mark the turn plan so priority skips to SBAs
        // (725.1c, 725.2c) and then cleanup or the next phase (725.1d, 725.2d).
        self.exile_stack::<J, L, G>(g, d, log, pc, end_turn)?;
        // CR 725.1, 725.2: remaining instructions of the resolving spell or
        // ability are not followed, regardless of what ends the routine.
        Ok(Some(0))
    }

    /// Drops every currently pending trigger (CR 725.1a, 725.2a).
    fn drop_pending<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (len, words) = {
            let r = g.regions();
            (r.pending.len(), r.pending_free.len())
        };
        let limit = self.work.staged.len().min(FLUSH_ROWS);
        for w in 0..words {
            let mut used = !g.regions().pending_free.get(w).copied().unwrap_or(u32::MAX);
            while used != 0 {
                let row = 32 * w + used.trailing_zeros() as usize;
                used &= used - 1;
                if row >= len {
                    break;
                }
                if self.staged > 0 && self.staged >= limit {
                    self.flush::<J, L, G>(g, d, log, pc)?;
                }
                let ev = Event::new(K::TriggerPut, 0)
                    .with_c(row as u32)
                    .with_cause(gx_state::event::emit::trig_put::DROP);
                self.stage(ev, pc)?;
            }
        }
        self.flush::<J, L, G>(g, d, log, pc)
    }

    /// Exiles every object on the stack (abilities cease via `PopStack`, spells
    /// move to exile via `ZoneMove`, CR 725.1b, 725.2b) in chunks bounded by
    /// the staging slice and [`FLUSH_ROWS`], then sets the
    /// pending end-turn or end-combat mark in `TurnPlan.skips`.
    fn exile_stack<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pc: u16,
        end_turn: bool,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let n = g.regions().n;
        let stack = zone::stack(n);
        let exile = pack_dest(zone::exile(n), Pos::Top);
        let limit = self.work.staged.len().min(FLUSH_ROWS);
        // Walk from the bottom of the stack toward the top (`seg[0]`, the
        // resolving object) so any multi-chunk suspension leaves the resolving
        // object on the stack until the final chunk with `SkipNext`.
        let mut skip_from_bottom = 0usize;
        loop {
            let (seg_len, item) = {
                let r = g.regions();
                let seg = zone::segment(r.order, r.zones, r.index, stack);
                let len = seg.len();
                let item = len.checked_sub(1 + skip_from_bottom).and_then(|idx| {
                    let &slot = seg.get(idx)?;
                    let s = r.slots.get(usize::from(slot))?;
                    let obj = ObjRef {
                        slot,
                        incarnation: s.incarnation,
                    };
                    Some((idx, obj.to_u32(), s.stack_source != 0))
                });
                (len, item)
            };
            let Some((idx, obj, ability)) = item else {
                break;
            };
            // Engine point (CR 725.1b, 701.20a): wrong, a card shown for an ability stays shown as the turn ends.
            let hides = ability && !gx_state::mutant::on("ended-turn-leaves-the-card-shown");
            let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
            let hide = (hides.then(|| ObjRef::from_u32(obj)))
                .and_then(|o| crate::control::activate::hand_conceal(g, o, staged));
            // The last row waits for the mark that follows it.
            let rows = 1 + usize::from(hide.is_some()) + usize::from(idx == 0);
            if self.staged > 0 && self.staged + rows > limit {
                self.flush::<J, L, G>(g, d, log, pc)?;
                let after = {
                    let r = g.regions();
                    zone::segment(r.order, r.zones, r.index, stack).len()
                };
                skip_from_bottom = skip_from_bottom.saturating_sub(seg_len.saturating_sub(after));
                continue;
            }
            skip_from_bottom += 1;
            let ev = if ability {
                Event::new(K::PopStack, 0)
                    .with_a(obj)
                    .with_cause(Cause::Cease as u8)
            } else if end_turn && gx_state::mutant::on("end-turn-leaves-stack-in-graveyard")
                || !end_turn && gx_state::mutant::on("end-combat-leaves-stack-in-graveyard")
            {
                // Engine points (CR 725.1b, 725.2b): wrong, a spell goes to its
                // owner's graveyard instead of exile.
                Event::zone_move(0, obj, owner_graveyard(g, obj), Cause::Resolve)
            } else {
                // CR 800.4a: the resolving spell itself, once its caster has left, goes as they did.
                crate::control::leave::held_move(&g.regions_ref(), ObjRef::from_u32(obj))
                    .unwrap_or(Event::zone_move(0, obj, exile, Cause::Exile))
            };
            self.stage(ev, pc)?;
            // CR 702.49b: a card the ability showed is hidden again.
            if let Some(hide) = hide {
                self.stage(hide, pc)?;
            }
        }
        if self.staged > 0 && self.staged >= limit {
            self.flush::<J, L, G>(g, d, log, pc)?;
        }
        let active = g.regions().turn_plan.active;
        let kind = if end_turn {
            turn_end::END_TURN
        } else {
            turn_end::END_COMBAT
        };
        self.stage(
            Event::new(K::SkipNext, 0)
                .with_seat(active)
                .with_c(u32::from(kind)),
            pc,
        )?;
        self.flush::<J, L, G>(g, d, log, pc)
    }

    /// `ADD_TURN seat` (CR 500.7); with `#1` the turn has a tag of its own, for the delayed trigger
    /// that waits for it (`trigger::its_turn`).
    fn add_turn<G: EmitStore>(&mut self, g: &mut G, at: &At<'_, '_>) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let Some(s) = self.val(at.routine, at.ins.args[0], pc, op)? else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        let tag = match at.ins.args[1] {
            Arg::None | Arg::Imm(0) => 0,
            Arg::Imm(1) => {
                let tag = crate::trigger::its_turn::free_tag(g, self.work.derive.prog);
                tag.ok_or(ExecError::TurnTags(pc))?
            }
            _ => return Err(ExecError::Operand { pc, op }),
        };
        let ev = Event::new(K::AddTurn, 0).with_seat(s);
        self.stage(ev.with_flags(tag), pc)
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
        let row = Event::new(K::AddStep, 0).with_c(step | after << 8);
        self.stage(row.with_b(join_newest(g)), pc)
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
            // CR 509.3e: a removed blocker changes each count it was part of.
            let blocked = super::enter_blocking::blocked_by(g, o);
            self.stage(Event::new(K::RemoveFromCombat, 0).with_a(o), pc)?;
            // Engine point (CR 506.4c): an attacker of the removed permanent leaves too.
            if gx_state::mutant::on("attacked-removal-drops-attackers") {
                let mut i = 0;
                while let Some(c) = g.regions().combatants.get(i).copied() {
                    i += 1;
                    if c.obj != 0
                        && c.target == o
                        && c.flags & gx_state::event::emit::combat_role::MASK
                            == gx_state::event::emit::combat_role::ATTACKER
                    {
                        self.stage(Event::new(K::RemoveFromCombat, 0).with_a(c.obj), pc)?;
                    }
                }
            }
            let seat = crate::control::step::active(g);
            // Engine point (CR 509.3e): the removed blocker stages no count row.
            let blocked = if gx_state::mutant::on("removed-blocker-count-unstaged") {
                [None; 4]
            } else {
                blocked
            };
            for (atk, n) in blocked.into_iter().flatten() {
                let ev = super::enter_blocking::blockers_changed(atk, n, n.saturating_sub(1), seat);
                self.stage(ev, pc)?;
            }
        }
        Ok(())
    }

    /// `ENTER_ATTACKING -, target, #how` (CR 508.4, 611.3c): what the ops after it put onto the
    /// battlefield attacks `target` as it enters, until the next op of this kind. A target that can't be
    /// attacked is none; with [`next_attack::ANY`] the first opponent stands in for it, and the
    /// controller chooses once it is there (`RESELECT`).
    #[cold]
    #[inline(never)]
    fn next_attacks<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
        how: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        // In a held batch each op covers the rows staged since the one before.
        if self.arriving.kind != 0 {
            self.mark_arrivals(g);
        }
        self.arriving = Event::ZERO;
        let cursor = g.regions().turn_plan.cursor;
        if how & next_attack::OFF != 0 || !(id::BEGIN_COMBAT..=id::END_COMBAT).contains(&cursor) {
            return Ok(());
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(at.pc))?;
        let active = g.regions().turn_plan.active;
        let (n, first) = (seats(g) as u32, u32::from(active));
        let named = self
            .val(at.routine, at.ins.args[1], at.pc, at.ins.op)?
            .filter(|&t| attackable(g, d, t, active).is_some());
        let any = how & next_attack::ANY != 0;
        let target = named.or_else(|| {
            let mut others = (1..n).map(|i| (first + i) % n).filter(|_| any);
            others.find(|&s| attackable(g, d, s, active).is_some())
        });
        if let Some(t) = target {
            self.arriving = crate::act::joins::marker(t);
        }
        Ok(())
    }

    /// Stages the marker of [`Exec::next_attacks`] behind the rows it covers, if any of them puts
    /// something onto the battlefield. With no room for it, the plain op does the work.
    #[cold]
    #[inline(never)]
    pub(in crate::exec) fn mark_arrivals<G: EmitStore + ?Sized>(&mut self, g: &mut G) {
        use crate::act::joins;
        let n = g.regions().n;
        let rows = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let mut since = rows.iter().rev().take_while(|e| !joins::is(e));
        if since.any(|e| joins::enters(n, e))
            && let Some(row) = self.work.staged.get_mut(self.staged)
        {
            *row = self.arriving;
            self.staged += 1;
        }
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
        let [a, b, c] = at.ins.args;
        if let Arg::Imm(how) = c {
            return self.next_attacks(g, d, at, how);
        }
        self.arriving = Event::ZERO;
        let (Some(o), Some(t)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(());
        };
        let Some(si) = live(g, o) else { return Ok(()) };
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let active = g.regions().turn_plan.active;
        let l = look(g, d, si);
        // Engine point (CR 508.4e): wrong, for a creature already attacking a
        // later effect's choice of what it attacks replaces the earlier one.
        if gx_state::mutant::on("last-enter-attacking-wins")
            && l.status & status::ATTACKING != 0
            && let Some(def) = attackable(g, d, t, active)
        {
            let ev = Event::new(K::ReselectAttack, 0).with_a(o).with_b(t);
            return self.stage(ev.with_c(u32::from(def) + 1), pc);
        }
        if let Some(ev) = entered_attacker(g, d, o, t) {
            self.stage(ev, pc)?;
            // Engine point (CR 508.4d, 506.3d): it enters as a blocked attacker.
            if gx_state::mutant::on("entered-attacker-blocked") {
                self.stage(
                    Event::new(K::DeclareBlocker, 0)
                        .with_a(o)
                        .with_flags(super::enter_blocking::BECOME_BLOCKED),
                    pc,
                )?;
            }
        }
        Ok(())
    }
}

/// The zone, status, controller and card types of slot `si`.
/// Caller pulled `ViewId::Chars`.
fn look<G: EmitStore + Source>(g: &mut G, d: &G::Derived, si: usize) -> Look
where
    G::Derived: Buffer,
{
    let n = g.regions().n;
    let (zn, status, protector) = g.regions().slots.get(si).map_or((u8::MAX, 0, None), |s| {
        (
            s.zone,
            s.status,
            gx_state::event::emit::protector_of(s.cmdr),
        )
    });
    let e = gx_view::chars::get(&d.view(), si);
    Look {
        on_battlefield: zn == zone::battlefield(n),
        status,
        controller: e.as_ref().map_or(u8::MAX, |e| e.controller()),
        protector,
        types: e.as_ref().map_or(0, gx_view::chars::types),
    }
}

/// Defending seat of target `t` of `ENTER_ATTACKING` when `active` may
/// attack it (CR 506.3c, 508.4a, 310.9b, 310.9d): a live opponent, a
/// planeswalker an opponent controls, or a battle an opponent protects.
/// Caller pulled `ViewId::Chars`.
fn attackable<G: EmitStore + Source>(g: &mut G, d: &G::Derived, t: u32, active: u8) -> Option<u8>
where
    G::Derived: Buffer,
{
    let n = seats(g);
    let left = g
        .regions()
        .header
        .seat_fields
        .get(LEFT_AT)
        .copied()
        .unwrap_or(0);
    // Engine point (CR 508.4b): a seat that left the game is still attackable.
    let left = if gx_state::mutant::on("left-seat-still-attacked") {
        0
    } else {
        left
    };
    let defending =
        |seat: u32| seat != u32::from(active) && (seat as usize) < n && left & (1 << seat) == 0;
    if t < SEAT_LIMIT {
        return defending(t).then_some(t as u8);
    }
    let ti = live(g, t)?;
    let l = look(g, d, ti);
    let def = if l.types & ty::BATTLE != 0 {
        l.protector
    } else {
        Some(l.controller)
    };
    // Engine point (CR 506.3c): any permanent may be attacked.
    let any = gx_state::mutant::on("unattackable-target-enters");
    (l.on_battlefield && (any || l.types & (ty::PLANESWALKER | ty::BATTLE) != 0))
        .then_some(def?)
        .filter(|&s| defending(u32::from(s)))
}

/// The row that puts creature `o`, on the battlefield, onto the attack against `t` without
/// declaring it, or `None` for one that enters but never attacks (CR 506.3, 508.4).
/// Caller pulled `ViewId::Chars`.
pub(crate) fn entered_attacker<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    o: u32,
    t: u32,
) -> Option<Event>
where
    G::Derived: Buffer,
{
    let si = live(g, o)?;
    let active = g.regions().turn_plan.active;
    let l = look(g, d, si);
    // CR 506.3, 506.3a, 506.3b, 506.3f: a creature (and no battle) under the attacking
    // seat's control; anything else enters but never attacks.
    // Engine points (CR 506.3a, 506.3b): a noncreature enters attacking; a creature
    // under another seat's control enters attacking.
    let any_type = crate::control::combat::noncreature_attacks();
    let any_seat = crate::control::combat::foreign_creature_attacks();
    let fit = l.on_battlefield
        && l.status & (status::ATTACKING | status::BLOCKING) == 0
        && (any_type || l.types & ty::CREATURE != 0)
        && l.types & ty::BATTLE == 0
        && (any_seat || l.controller == active);
    // Engine point (CR 508.4c): a creature put onto the attack never attacks.
    let dropped = gx_state::mutant::on("entered-attacker-dropped");
    if !fit || dropped {
        return None;
    }
    let def = attackable(g, d, t, active)?;
    Some(
        Event::new(K::DeclareAttacker, 0)
            .with_a(o)
            .with_b(t)
            .with_seat(active)
            .with_c(u32::from(def) + 1)
            // Engine point (CR 508.4): the creature counts as declared.
            .with_flags(if gx_state::mutant::on("attacking-token-was-declared") {
                0
            } else {
                ENTERED
            }),
    )
}

/// The top of `obj`'s owner's graveyard, read only by the wrong branches of
/// engine points `end-turn-leaves-stack-in-graveyard` and
/// `end-combat-leaves-stack-in-graveyard` (CR 725.1b, 725.2b).
#[cold]
fn owner_graveyard<G: EmitStore>(g: &mut G, obj: u32) -> u32 {
    let slot = usize::from(ObjRef::from_u32(obj).slot);
    let owner = g.regions().slots.get(slot).map_or(0, |s| s.owner());
    pack_dest(zone::graveyard(usize::from(owner)), Pos::Top)
}
