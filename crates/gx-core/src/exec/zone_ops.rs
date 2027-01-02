//! `gx-core::exec` countering a spell or an ability (CR 701.6a, 101.2):
//! `COUNTER obj, zone`.
//!
//! A countered spell goes to its owner's graveyard, or where the effect says
//! instead (CR 614.6), or to exile when it was cast with flashback, whatever the
//! effect says (CR 701.6a, 702.34a); a countered ability leaves the
//! stack and ceases to exist. Only an object on the stack is countered, so
//! anything else does nothing.
//!
//! CR 101.2: a spell whose face says it can't be countered is not countered
//! at all — "can't" wins over "counter target spell" — so the counterspell
//! resolves and leaves it on the stack (`Program::cant_be_countered`).
//!
//! CR 603.1a: a triggered ability whose text says it can't be countered is left
//! on the stack the same way (`Program::trigger_cant_be_countered`).
//!
//! Cost: none when absent; present, one slot read.

use gx_state::event::{EmitStore, Event, EventKind as K, push_ability};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source, ViewId};

use super::codes::{position, zone_of};
use super::error::derive_err;
use super::{Exec, ExecError, live, zone_code};
use gx_prog::op::{Arg, Opcode};

/// The zone and place a countered spell in slot `s` goes to by the operand `to`: its owner's
/// graveyard with none (CR 701.6a, 701.6b), else the owner's hand or library, or exile (CR
/// 614.6). `None` for another zone.
fn countered_to(s: &Slot, n: usize, to: Arg) -> Option<(u8, Pos)> {
    // Engine point (CR 614.6): wrong, a countered spell goes to the graveyard whatever is said.
    let yard = gx_state::mutant::on("countered-spell-always-to-graveyard");
    if let Arg::Imm(zop) = to
        && !yard
    {
        let (code, at) = (zop as u8, (zop >> 8) as u8);
        let pos = match at {
            position::TOP => Pos::Top,
            position::BOTTOM => Pos::Bottom,
            _ => return None,
        };
        let fits = matches!(
            code,
            zone_code::HAND | zone_code::LIBRARY | zone_code::EXILE
        );
        let to = zone_of(code, usize::from(s.owner()), n).filter(|_| fits)?;
        return Some((to, pos));
    }
    // Engine point (CR 701.6a): wrong, a countered spell is exiled.
    if gx_state::mutant::on("countered-to-exile") {
        return Some((zone::exile(n), Pos::Top));
    }
    // Engine point (CR 701.6b): wrong, it goes to its controller's graveyard.
    let seat = if gx_state::mutant::on("counter-to-controllers-yard") {
        s.controller()
    } else {
        s.owner()
    };
    Some((zone::graveyard(usize::from(seat)), Pos::Top))
}

impl Exec<'_> {
    /// Whether the object in slot `si` of the stack can't be countered (CR 101.2: "can't" wins over
    /// "counter target spell"): the spell (`card`, `face`) says so of itself, a permanent says so of
    /// it, or the triggered ability `routine` says so (CR 603.1a). The one place that asks.
    fn uncounterable<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (si, card, face): (usize, u16, u8),
        ability: bool,
        routine: Option<u16>,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let prog = self.work.derive.prog;
        if ability {
            if routine.is_some_and(|r| prog.trigger_cant_be_countered(r))
                && !gx_state::mutant::on("trigger-cant-be-countered-ignored")
            {
                return Ok(true);
            }
            if prog.rare() & gx_prog::rare::WIDE_RULE == 0 {
                return Ok(false);
            }
            (self.work.derive)
                .pull(&*g, d, ViewId::Chars)
                .map_err(derive_err(pc))?;
            return Ok(crate::control::player_rules::abilities_stay(
                prog,
                g,
                &d.view(),
                si,
            ));
        }
        let own = prog.cant_be_countered(card, face);
        let always = own.is_some_and(|c| c.kind == gx_prog::spell::cond::NONE);
        if always && !gx_state::mutant::on("cant-be-countered-ignored") {
            return Ok(true);
        }
        // CR 611.3a: while its own condition holds, for the player who controls it.
        if let Some(c) = own.filter(|_| !always) {
            (self.work.derive.pull(&*g, d, ViewId::Chars)).map_err(derive_err(pc))?;
            let o = g
                .regions()
                .slots
                .get(si)
                .map(|s| (s.controller(), s.incarnation));
            let (ctl, incarnation) = o.ok_or(ExecError::Slots(pc))?;
            let slot = si as u16;
            let spell = ObjRef { slot, incarnation }.to_u32();
            let holds = crate::trigger::cond::holds(g, &*d, prog, c, ctl, spell, None);
            if holds || gx_state::mutant::on("uncounterable-condition-unasked") {
                return Ok(true);
            }
        }
        let marked = prog.has_turn_rules() || crate::mana::rider::shields(prog);
        if marked && crate::marks::turn_rule::shields(g, prog, si) {
            return Ok(true);
        }
        if prog.rare() & gx_prog::rare::WIDE_RULE == 0
            && !crate::control::player_rules::can_give(prog)
        {
            return Ok(false);
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        Ok(crate::control::player_rules::cant_be_countered(
            prog,
            g,
            &d.view(),
            si,
            self.stack_obj,
        ))
    }

    /// Runs `COUNTER` of the object `v` names (CR 701.6a, 113.7, 702.34a): a
    /// countered spell goes to its owner's graveyard or the zone `to` names (or
    /// exile if cast with flashback); a countered ability leaves the stack and ceases to exist.
    pub(super) fn counter_op<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: gx_state::rng::ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (v, a, to): (u32, Arg, Arg),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Some(si) = live(g, v) else {
            return Ok(());
        };
        let n = g.regions().n;
        let Some((inc, zn, dest, ability, card, face, routine)) =
            g.regions().slots.get(si).map(|s| {
                let dest = match crate::control::cast::origin::leave_to_slot(s, n) {
                    Some(z) => Some((z, Pos::Top)),
                    None => countered_to(s, n, to),
                };
                (
                    s.incarnation,
                    s.zone,
                    dest,
                    s.stack_source != 0,
                    s.card,
                    s.face,
                    // A compiled triggered ability's `stack_ability` is its routine id.
                    (s.cast_flags & (push_ability::ACTIVATED | push_ability::PROGRAM)
                        == push_ability::PROGRAM)
                        .then_some(s.stack_ability),
                )
            })
        else {
            return Ok(());
        };
        if self.uncounterable(g, d, (si, card, face), ability, routine, pc)? {
            return Ok(());
        }
        if zn != zone::stack(n) {
            return Ok(());
        }
        // CR 113.9: an effect that counters abilities counters the ability.
        if ability && gx_state::mutant::on("counter-ignores-abilities") {
            return Ok(());
        }
        let obj = ObjRef {
            slot: si as u16,
            incarnation: inc,
        };
        if ability {
            let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
            let hide = crate::control::activate::hand_conceal(g, obj, staged);
            self.stage(
                Event::new(K::PopStack, 0)
                    .with_a(obj.to_u32())
                    .with_cause(Cause::Counter as u8),
                pc,
            )?;
            // CR 702.49b: a card the ability showed is hidden again.
            if let Some(hide) = hide {
                self.stage(hide, pc)?;
            }
        } else {
            let op = Opcode::Counter;
            let (to, pos) = dest.ok_or(ExecError::Operand { pc, op })?;
            self.stage(
                Event::zone_move(0, obj.to_u32(), pack_dest(to, pos), Cause::Counter),
                pc,
            )?;
            self.moved_via::<J, L, G, C>(g, d, log, (a, obj), (pc, chance))?;
        }
        Ok(())
    }
}
