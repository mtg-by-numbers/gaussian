//! `gx-core::exec` `GRANT_RULE kind, n` (CR 611.2a, 305.2): gives the
//! resolving ability's controller a player rule until the turn ends.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md) ("Player rules").
//!
//! One `LinkSet` with `a` the object that resolves (`stack_obj`: the spell or
//! the ability on the stack, live while its op runs; the ability's source when
//! a run names none) and `b = TURN_RULE | pack(seat, kind, n) << 16`, where
//! `seat` is the controller (`ctx.controller`). The readers
//! (`control::land::limit`) add the rows of a seat to the rules of the
//! permanents it controls: the rule is the seat's, so it stays when the source
//! leaves, and a source sacrificed as a cost gives it all the same (CR 113.7a).
//! Each resolution has its own owner, so one permanent that gives the rule
//! twice in a turn writes two rows that add up (CR 305.2); the row is keyed by
//! owner, id and value (`LINK_BY_VALUE`). Nothing frees a row whose owner has
//! left but the turn sweep (`marks::link::TURN_RULE`); a row that lasts until
//! the seat's next turn (`turn_rule::UNTIL_TURN`, value bit 15) is spared by
//! it and ends as that seat's turn begins (`step::end_turn_start`). One resolution that
//! gives the same rule twice is refused by the compiler (`engine:turn rule`).
//! The kind's `FOR_GAME` bit writes `GAME_RULE` instead, a row no sweep frees.
//!
//! Declared by `route.rs` with `#[path]`. Cost: one staged event per op.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::marks::link::{GAME_RULE, TURN_RULE};
use crate::marks::turn_rule::{self, pack};
use gx_prog::player_rule::{FOR_GAME, UNTIL_NEXT_TURN};
use gx_state::store::ObjRef;

impl Exec<'_> {
    /// `GRANT_RULE kind, n` (CR 611.2a, 305.2).
    pub(super) fn grant_rule_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let [k, n, _] = ins.args;
        let (kind, n) = (Self::imm(k), Self::imm(n));
        // The kind operand's bit 4: the rule lasts until the seat's next turn
        // begins, not to the turn's end (CR 611.2a, 500.1).
        let until = kind & UNTIL_NEXT_TURN != 0;
        let kind = kind & !UNTIL_NEXT_TURN;
        // Bit 5: the rule lasts the rest of the game (CR 611.2a, 402.2).
        let game = kind & FOR_GAME != 0;
        let kind = kind & !FOR_GAME;
        if kind > 15 || n > 255 {
            return Err(ExecError::Operand { pc, op: ins.op });
        }
        let slot = |c: Ctx| self.ctx.slots.get(c as usize).copied().unwrap_or(0);
        let seat = slot(Ctx::Controller) as u8;
        // CR 113.7a: the resolving object is the owner, not the source, which
        // a cost may have sacrificed.
        let owner = if self.stack_obj != 0 {
            self.stack_obj
        } else {
            slot(Ctx::Source)
        };
        // Wrong on purpose under a mutant: the source owns the row.
        let by_source = gx_state::mutant::on("turn-rule-owned-by-source");
        let owner = if by_source { slot(Ctx::Source) } else { owner };
        // CR 400.7: an owner that is not live cannot have a row. The spell that
        // moved itself earlier in its own resolution ("exile it") is the same
        // slot as a new object: the row is owned by what the slot holds now,
        // which no reader asks.
        let owner = if live(g, owner).is_some() {
            owner
        } else if by_source || gx_state::mutant::on("grant-rule-owner-left") {
            // Wrong on purpose under a mutant: an owner that moved is no owner
            // (the source's own row is not found again either).
            return Ok(());
        } else {
            let slot = ObjRef::from_u32(owner).slot;
            match g.regions().slots.get(usize::from(slot)) {
                Some(s) if s.zone != gx_state::zone::NONE => ObjRef {
                    slot,
                    incarnation: s.incarnation,
                }
                .to_u32(),
                _ => return Ok(()),
            }
        };
        let value = pack(seat, kind as u8, n as u8) | if until { turn_rule::UNTIL_TURN } else { 0 };
        // Wrong on purpose under a mutant: a rule for the game ends with the turn.
        let id = if game && !gx_state::mutant::on("game-rule-ends-with-turn") {
            GAME_RULE
        } else {
            TURN_RULE
        };
        let ev = Event::new(K::LinkSet, 1)
            .with_a(owner)
            .with_b(u32::from(id) | (u32::from(value) << 16))
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        self.stage(ev, pc)
    }
}
