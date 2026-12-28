//! `gx-core::exec` the `MOVE` op: one object to a zone (CR 400, 701).
//!
//! `MOVE obj, #zone|position, #cause` stages one `ZoneMove` of the object (a
//! library position "Nth from the top" too, CR 401.7) and
//! returns the object for the caller's follow-up (`moved`). Cost: one slot
//! read and one event.

use gx_prog::op::{Arg, Instr, Opcode, SHOWN_MOVE};
use gx_state::event::emit::seen;
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source, ViewId};

use crate::control::cast::origin::leave_to_slot;

use super::{Exec, ExecError, Routine, derive_err, position, zone_code, zone_of};

/// The zone a spell in slot `s` is exiled to when an effect moves it off the
/// stack (CR 702.34a: exiled instead of put anywhere else any time it would
/// leave the stack), `None` for any other object.
pub(super) fn stack_exit(s: &Slot, n: usize) -> Option<u8> {
    if s.zone == zone::stack(n) {
        leave_to_slot(s, n)
    } else {
        None
    }
}

/// The `b` of a move to zone `to` with the cause operand `cause`: whether every player sees which card it is
/// (`SHOWN_MOVE`), which only a library and a hand ask.
pub(super) fn shown(cause: u16, to: u8, n: usize) -> u32 {
    let hidden = matches!(
        zone::kind(to, n),
        zone::ZoneKind::Library | zone::ZoneKind::Hand
    );
    let asks = cause & SHOWN_MOVE != 0 && hidden;
    u32::from(asks) * seen::SHOWN
}

/// Whether `EXILE` moves an object from zone `zn`: from any zone (CR 406.7,
/// 701.13a).
pub(super) fn exile_from(zn: u8, n: usize) -> bool {
    // Engine point (CR 701.13a): wrong, only a permanent or a spell is exiled.
    if gx_state::mutant::on("exile-only-from-play") {
        return zn == zone::battlefield(n) || zn == zone::stack(n);
    }
    zn != zone::NONE
}

/// Whether an indestructible permanent survives `op`: a destroy only
/// (CR 702.12b); a sacrifice moves it all the same (CR 701.8c).
pub(super) fn spares_indestructible(op: Opcode) -> bool {
    op == Opcode::Destroy
        // Engine point (CR 701.8c): wrong, indestructible stops a sacrifice.
        || (op == Opcode::Sacrifice && gx_state::mutant::on("indestructible-stops-sacrifice"))
}

impl Exec<'_> {
    /// Wrong engine (`sacrifice-that-needs-a-creature`, CR 700.7): a
    /// sacrifice `MOVE` of an object that has stopped being a creature is
    /// let go, as if "that creature" were tested against its type again.
    pub(super) fn sacrifice_rechecked<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let [a, _, c] = ins.args;
        if Self::imm(c) != Cause::Sacrifice as u16
            || !gx_state::mutant::on("sacrifice-that-needs-a-creature")
        {
            return Ok(false);
        }
        let Some(x) = self.val(routine, a, pc, ins.op)? else {
            return Ok(false);
        };
        let Some(si) = self.find_for_action(g, x) else {
            return Ok(false);
        };
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        Ok(gx_view::chars::get(&d.view(), si)
            .is_some_and(|e| gx_view::chars::types(&e) & crate::control::combat::ty::CREATURE == 0))
    }

    /// Stages `MOVE`'s one `ZoneMove` and returns the moved object, with the
    /// owner whose library must be shuffled after the move, also when the
    /// object is exiled instead of joining it (CR 701.24c; the caller flushes,
    /// shuffles and runs `moved`). `None` when the operand names no object.
    pub(super) fn move_stage<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<Option<(ObjRef, Option<u8>)>, ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let Some(x) = self.val(routine, a, pc, op)? else {
            return Ok(None);
        };
        let Some(si) = self.find_for_action(g, x) else {
            return Ok(None);
        };
        let zop = Self::imm(b);
        let cause = Cause::from_u8(Self::imm(c) as u8).ok_or(bad)?;
        if matches!(cause, Cause::Create | Cause::Cease | Cause::Meld)
            || Self::imm(c) & !SHOWN_MOVE > 0xff
        {
            return Err(bad);
        }
        let n = g.regions().n;
        let (obj, owner, exit) = {
            let r = g.regions();
            let Some(s) = r.slots.get(si) else {
                return Ok(None);
            };
            // CR 702.34a: a spell cast from a graveyard is exiled instead of
            // being put anywhere else any time it would leave the stack.
            let exit = stack_exit(s, n);
            (
                ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                },
                // Engine point (CR 400.3): wrong, a card goes to its
                // controller's library, hand or graveyard.
                if gx_state::mutant::on("move-to-controllers-zone") {
                    s.controller() as usize
                } else {
                    s.owner() as usize
                },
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
            // CR 401.7: `k` cards above it, or the bottom of a shorter library.
            k if k > position::FROM_TOP && zop as u8 == zone_code::LIBRARY => {
                Pos::FromTop(u16::from(k & !position::FROM_TOP))
            }
            // CR 401.7, 608.2h: the same, with a number that was counted before.
            k if k & !position::REGISTER == position::BENEATH
                && zop as u8 == zone_code::LIBRARY =>
            {
                let r = Arg::Reg(k & position::REGISTER);
                let above = self.val(routine, r, pc, op)?.unwrap_or(0);
                Pos::FromTop(above.min(0xFFFE) as u16)
            }
            _ => return Err(bad),
        };
        let (to, pos) = exit.map_or((to, pos), |z| (z, Pos::Top));
        // Engine point (CR 121.5): wrong, a card put into its owner's hand
        // from the library is drawn.
        let drawn = gx_state::mutant::on("move-to-hand-is-draw")
            && to == gx_state::zone::hand(owner)
            && g.regions()
                .slots
                .get(si)
                .is_some_and(|s| s.zone == gx_state::zone::library(owner));
        self.stage(
            if drawn {
                Event::draw(0, owner as u8, obj.to_u32())
            } else {
                Event::zone_move(0, obj.to_u32(), pack_dest(to, pos), cause).with_b(shown(
                    Self::imm(c),
                    to,
                    n,
                ))
            },
            pc,
        )?;
        // The move first, then the shuffle of the owner's library: shuffled
        // even when the object went elsewhere instead (CR 701.24c).
        let redirected = exit.is_some() && gx_state::mutant::on("shuffle-skipped-when-redirected");
        let shuffle =
            ((zop >> 8) as u8 == position::SHUFFLED_IN && !redirected).then_some(owner as u8);
        Ok(Some((obj, shuffle)))
    }
}
