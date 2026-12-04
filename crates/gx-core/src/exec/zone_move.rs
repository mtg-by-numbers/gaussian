//! `gx-core::exec` the `MOVE` op: one object to a zone (CR 400, 701).
//!
//! `MOVE obj, #zone|position, #cause` stages one `ZoneMove` of the object and
//! runs the follow-up (`moved`). Cost: one slot read and one event.

use gx_prog::op::Instr;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use crate::control::cast::origin::leave_to_slot;

use super::{Exec, ExecError, Routine, position, zone_code, zone_of};

impl Exec<'_> {
    /// Runs `MOVE`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn move_step<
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
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let Some(x) = self.val(routine, a, pc, op)? else {
            return Ok(());
        };
        let Some(si) = self.find_for_action(g, x) else {
            return Ok(());
        };
        let zop = Self::imm(b);
        let cause = Cause::from_u8(Self::imm(c) as u8).ok_or(bad)?;
        if matches!(cause, Cause::Create | Cause::Cease | Cause::Meld) || Self::imm(c) > 0xff {
            return Err(bad);
        }
        let n = g.regions().n;
        let (obj, owner, exit) = {
            let r = g.regions();
            let Some(s) = r.slots.get(si) else {
                return Ok(());
            };
            // CR 702.34a: a spell cast from a graveyard is exiled instead of
            // being put anywhere else any time it would leave the stack.
            let exit = if s.zone == zone::stack(n) {
                leave_to_slot(s, n)
            } else {
                None
            };
            (
                ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                },
                s.owner() as usize,
                exit,
            )
        };
        let to = zone_of(zop as u8, owner, n).ok_or(bad)?;
        let pos = match (zop >> 8) as u8 {
            position::TOP => Pos::Top,
            position::BOTTOM => Pos::Bottom,
            position::SHUFFLED_IN if zop as u8 == zone_code::LIBRARY => {
                self.need_flush(pc)?;
                Pos::Top
            }
            _ => return Err(bad),
        };
        let (to, pos) = exit.map_or((to, pos), |z| (z, Pos::Top));
        self.stage(
            Event::zone_move(0, obj.to_u32(), pack_dest(to, pos), cause),
            pc,
        )?;
        if (zop >> 8) as u8 == position::SHUFFLED_IN && exit.is_none() {
            // The move first, then the shuffle of the library it joined.
            self.flush::<J, L, G>(g, d, log, pc)?;
            self.shuffle(g, chance, owner as u8, pc)?;
        }
        self.moved::<J, L, G>(g, d, log, a, obj, pc)?;
        Ok(())
    }
}
