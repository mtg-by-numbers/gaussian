//! `gx-core::exec` `ATTACK_NEXT_TURN seat, obj` (CR 508.1d, 611.2a, 500.1): the
//! creatures `seat` controls attack `obj` during `seat`'s next turn if able.
//!
//! Design: [10-combat.md](../../../docs/hld/10-combat.md) ("Attack requirements").
//!
//! One `LinkSet` with `a` the object to attack and `b = TURN_RULE | value << 16`,
//! the value `pack(seat, ATTACK_OBJECT, skip) | UNTIL_TURN`. The row outlasts the
//! turn it is made in (`UNTIL_TURN`), is read at that seat's declare-attackers
//! step (`control::combat::require`) and is freed as that seat's turn is cleaned
//! up (`control::step::ends`). `skip` is 1 when the seat is the active player as
//! the row is made: that turn is not its "next" turn, so the cleanup only clears
//! `skip` and the row serves the seat's following turn. One row per object and
//! seat: a second grant of the same pair is the same row (`LINK_BY_VALUE`).

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::marks::link::TURN_RULE;
use crate::marks::turn_rule::{self, pack};
use gx_prog::player_rule::kind::ATTACK_OBJECT;

impl Exec<'_> {
    /// `ATTACK_NEXT_TURN seat, obj` (CR 508.1d, 611.2a).
    pub(super) fn attack_next_turn_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [s, o, _] = at.ins.args;
        let (Some(s), Some(o)) = (
            self.val(at.routine, s, pc, op)?,
            self.val(at.routine, o, pc, op)?,
        ) else {
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        // Wrong on purpose under a mutant (CR 508.1d): the controller is bound, not the player.
        let seat = if gx_state::mutant::on("attack-next-turn-binds-controller") {
            self.ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(seat, |&c| c as u8)
        } else {
            seat
        };
        // CR 400.7: an object that has left has nothing to attack.
        if live(g, o).is_none() {
            return Ok(());
        }
        let value = pack(seat, ATTACK_OBJECT, 0) | turn_rule::UNTIL_TURN;
        let ev = Event::new(K::LinkSet, 1)
            .with_a(o)
            .with_b(u32::from(TURN_RULE) | (u32::from(value) << 16))
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        self.stage(ev, pc)
    }
}
