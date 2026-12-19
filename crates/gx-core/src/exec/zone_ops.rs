//! `gx-core::exec` countering a spell or an ability (CR 701.6a, 101.2):
//! `COUNTER obj`.
//!
//! A countered spell goes to its owner's graveyard (or to exile when it was
//! cast with flashback, CR 701.6a, 702.34a); a countered ability leaves the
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
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, live};

/// The zone a countered spell in slot `s` goes to: its owner's graveyard
/// (CR 701.6a, 701.6b).
fn countered_to(s: &Slot, n: usize) -> u8 {
    // Engine point (CR 701.6a): wrong, a countered spell is exiled.
    if gx_state::mutant::on("countered-to-exile") {
        return zone::exile(n);
    }
    // Engine point (CR 701.6b): wrong, it goes to its controller's graveyard.
    let seat = if gx_state::mutant::on("counter-to-controllers-yard") {
        s.controller()
    } else {
        s.owner()
    };
    zone::graveyard(usize::from(seat))
}

impl Exec<'_> {
    /// Runs `COUNTER` of the object `v` names (CR 701.6a, 113.7, 702.34a): a
    /// countered spell goes to its owner's graveyard (or exile if cast with
    /// flashback); a countered ability leaves the stack and ceases to exist.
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
        (v, a): (u32, gx_prog::op::Arg),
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
                let to = crate::control::cast::origin::leave_to_slot(s, n)
                    .unwrap_or_else(|| countered_to(s, n));
                (
                    s.incarnation,
                    s.zone,
                    to,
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
        // CR 101.2: "can't" wins over "counter target spell".
        if !ability
            && self.work.derive.prog.cant_be_countered(card, face)
            && !gx_state::mutant::on("cant-be-countered-ignored")
        {
            return Ok(());
        }
        // CR 603.1a, 101.2: a triggered ability that says it can't be countered is
        // not countered either.
        if ability
            && routine.is_some_and(|r| self.work.derive.prog.trigger_cant_be_countered(r))
            && !gx_state::mutant::on("trigger-cant-be-countered-ignored")
        {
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
            let shown = g
                .regions()
                .slots
                .get(si)
                .map(|s| ObjRef::from_u32(s.stack_source))
                .and_then(|src| crate::control::activate::hand_conceal(g, src));
            self.stage(
                Event::new(K::PopStack, 0)
                    .with_a(obj.to_u32())
                    .with_cause(Cause::Counter as u8),
                pc,
            )?;
            // CR 702.49b: a card the ability showed is hidden again.
            if let Some((src, others)) = shown {
                self.stage(
                    Event::new(K::Conceal, 0)
                        .with_a(src.to_u32())
                        .with_b(others),
                    pc,
                )?;
            }
        } else {
            self.stage(
                Event::zone_move(0, obj.to_u32(), pack_dest(dest, Pos::Top), Cause::Counter),
                pc,
            )?;
            self.moved_via::<J, L, G, C>(g, d, log, (a, obj), (pc, chance))?;
        }
        Ok(())
    }
}
