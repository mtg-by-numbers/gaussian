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
//!
//! Declared by `route.rs` with `#[path]`. Cost: one staged event per op.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::marks::link::NEXT_SPELL_TYPE;
use crate::marks::turn_rule::{self, pack};
use gx_prog::player_rule::kind::NEXT_SPELL;
use gx_prog::player_rule::{UNTIL_NEXT_TURN, spells};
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
        // Bit 6: the second page of kinds (`player_rule::operand`).
        let kind = gx_prog::player_rule::of_operand(kind);
        if kind > 31 || n > 255 {
            return Err(ExecError::Operand { pc, op: ins.op });
        }
        let slot = |c: Ctx| self.ctx.slots.get(c as usize).copied().unwrap_or(0);
        let seat = slot(Ctx::Controller) as u8;
        // Wrong on purpose under a mutant: the source owns the row.
        let by_source = gx_state::mutant::on("turn-rule-owned-by-source");
        let owner = if by_source {
            Some(slot(Ctx::Source))
        } else {
            self.rule_owner(g)
        };
        let Some(owner) =
            owner.filter(|_| !by_source || live(g, self.resolving(by_source)).is_some())
        else {
            return Ok(());
        };
        let (turn, value) = pack(seat, kind as u8, n as u8);
        let value = value | if until { turn_rule::UNTIL_TURN } else { 0 };
        // CR 607.2d: a rule about the next spell of "the chosen type" keeps the type beside it; with none
        // chosen there is no such rule.
        if kind == u16::from(NEXT_SPELL) && n & spells::SET == 0 {
            let mut cx = gx_prog::filter::FilterCx {
                source: slot(Ctx::Source),
                ..Default::default()
            };
            crate::chosen::fill_ability(g, &mut cx, self.stack_obj);
            if cx.chosen_type == 0 {
                return Ok(());
            }
            let ty = Event::new(K::LinkSet, 1)
                .with_a(owner)
                .with_b(u32::from(NEXT_SPELL_TYPE) | u32::from(cx.chosen_type) << 16);
            self.stage(ty, pc)?;
        }
        let ev = Event::new(K::LinkSet, 1)
            .with_a(owner)
            .with_b(u32::from(turn) | (u32::from(value) << 16))
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        self.stage(ev, pc)
    }

    /// The object whose instruction runs: the one that resolves, else the source.
    fn resolving(&self, by_source: bool) -> u32 {
        if self.stack_obj != 0 && !by_source {
            self.stack_obj
        } else {
            self.ctx_of(Ctx::Source)
        }
    }

    /// The owner of a row that a resolving effect writes about a seat. CR 113.7a: the object that
    /// resolves, not the source, which a cost may have sacrificed. CR 400.7: an owner that is not live
    /// cannot have a row; the spell that moved itself earlier in its own resolution ("exile it") is the
    /// same slot as a new object, so the row is owned by what the slot holds now, which no reader asks.
    pub(super) fn rule_owner<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<u32> {
        let owner = self.resolving(false);
        if live(g, owner).is_some() {
            return Some(owner);
        }
        let slot = ObjRef::from_u32(owner).slot;
        let s = g.regions().slots.get(usize::from(slot))?;
        (s.zone != gx_state::zone::NONE).then(|| {
            ObjRef {
                slot,
                incarnation: s.incarnation,
            }
            .to_u32()
        })
    }
}
