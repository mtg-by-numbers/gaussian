//! `gx-core::exec` library ops (CR 701.23, 400.6): `SEARCH` and
//! `PUT_ONTO_BATTLEFIELD`; `SCRY` and `SURVEIL` are [`ExecError::Unsupported`]
//! (not built: they need `emit` to fold `LibraryOrder`, a `gx-state` change
//! outside this family's files).
//!
//! - `SEARCH rN, #filter, seat`: `rN` holds the search's counts on entry,
//!   `max | min << 8` (a `LOAD` before the op), and is not written. The op
//!   stops the run with [`ExecError::Choose`] of kind `LIBRARY` for `seat`
//!   (the searcher) at the op after it: the `Resolve` frame suspends and
//!   `exec::choice::library_resolve` poses the choice over the cards of that
//!   seat's library that pass the filter. The picks, `min` to `max` of them,
//!   land in set register `s0` (`control::choose::library`); a search for a
//!   quality may find nothing even when a card could (CR 701.23b), so
//!   `min` is 0 unless the search names no quality and an exact count.
//!   With [`SEARCH_LOOK`] set in the counts the op is a look's choice, not
//!   a search (CR 701.20e): the candidates are the cards of set register
//!   `s1` (the looked-at cards a `TAKE_TOP` holds) that pass the filter, and
//!   no `LookAt` of the whole library is made (the routine's `LOOK_AT` ops
//!   showed the looked-at cards); `min` is then bits 8 to 14.
//! - `PUT_ONTO_BATTLEFIELD o, seat, #flags`: one `ZoneMove` of `o` onto the
//!   battlefield by an effect (CR 400.6, cause `Effect`) under `seat`'s
//!   control (CR 110.2a). Flag bit 0: it enters tapped (CR 614.1d: the
//!   move's `b` carries `enter_face::TAPPED`, so it never "becomes
//!   tapped"). It goes through `act` like every move, so the entering
//!   object's own entry and any replacement see it. A card enters under its
//!   owner's control: a `seat` that is not the owner is not built
//!   (`Unsupported`; the lowering never emits one). A dead or stale object,
//!   or one already on the battlefield, does nothing.
//!
//! Cost: none when absent (a routine without these ops); present, a
//! `SEARCH` is one error return to the `Resolve` frame and a `PUT` one
//! staged row.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};
use crate::control::choose::kind;
use gx_view::ce::part::{Face, layout};

use super::faces::SPELL_TYPES;

mod scry;
pub(crate) use scry::State as ScryState;

/// `SEARCH`'s counts flag: a choice among the looked-at cards of `s1`
/// (the module doc).
pub const SEARCH_LOOK: u32 = 0x8000;

/// The set register a [`SEARCH_LOOK`] choice offers the cards of.
pub(crate) const LOOK_SET: u8 = 1;

/// `PUT_ONTO_BATTLEFIELD`'s flag bits (`c`).
pub mod put_flag {
    /// It enters tapped (CR 614.1d).
    pub const TAPPED: u16 = 1;
    /// It enters transformed: back face up (CR 712.11a, 701.27j).
    pub const TRANSFORMED: u16 = 2;
    /// It enters converted: back face up (CR 712.11a, 701.28h).
    pub const CONVERTED: u16 = 4;
}

impl Exec<'_> {
    /// Runs `SEARCH`, `SCRY`, `SURVEIL` or `PUT_ONTO_BATTLEFIELD`.
    pub(super) fn library_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        match ins.op {
            Opcode::Search => self.search(g, routine, ins, pc),
            Opcode::PutOntoBattlefield => {
                self.put_onto_battlefield::<J, L, G>(g, d, log, routine, ins, pc)
            }
            Opcode::Scry | Opcode::Surveil => {
                self.scry_step::<J, L, G>(g, d, log, routine, ins, pc)
            }
            other => Err(ExecError::Unsupported(other)),
        }
    }

    /// `SEARCH`: stops the run with the `LIBRARY` choice.
    fn search<G: EmitStore>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, _, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let Arg::Reg(_) = a else {
            return Err(bad);
        };
        let counts = self.val(routine, a, pc, op)?.ok_or(bad)?;
        let (max, min) = (counts as u8, (counts >> 8 & 0x7f) as u8);
        if min > max || counts > 0xffff {
            return Err(bad);
        }
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        if max == 0 {
            return Ok(());
        }
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::LIBRARY,
            seat,
            min,
            max,
            reg: 0,
        })
    }

    /// `PUT_ONTO_BATTLEFIELD`: stages the move and follows register `a` to the
    /// new object (CR 400.7).
    fn put_onto_battlefield<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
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
        let Some(si) = self
            .val(routine, a, pc, op)?
            .and_then(|o| self.find_for_action(g, o))
        else {
            return Ok(());
        };
        let Some(s) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        let flags = Self::imm(c);
        let back = flags & (put_flag::TRANSFORMED | put_flag::CONVERTED) != 0;
        if flags & !(put_flag::TAPPED | put_flag::TRANSFORMED | put_flag::CONVERTED) != 0 {
            return Err(bad);
        }
        let n = g.regions().n;
        let sl = g.regions().slots.get(si).copied().ok_or(bad)?;
        let departed = super::each::left(g, seat);
        // A card enters under its owner's control (CR 110.2a); the control
        // of another live seat is a continuous effect, not built. A departed
        // seat still stages its explicit seat so `act::entering` drops the
        // entry (CR 800.4b).
        if usize::from(sl.owner()) != usize::from(seat) && !departed {
            return Err(ExecError::Unsupported(op));
        }
        let bf = zone::battlefield(n);
        if sl.zone == bf {
            return Ok(());
        }
        let o = ObjRef {
            slot: si as u16,
            incarnation: sl.incarnation,
        };
        // CR 702.34a: a spell cast from a graveyard leaving the stack goes to
        // exile, not the battlefield.
        if let Some(to) = super::zone_move::stack_exit(&sl, n) {
            let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
            self.stage(ev, pc)?;
            return self.moved::<J, L, G>(g, d, log, a, o, pc);
        }
        let mut face = if flags & put_flag::TAPPED != 0 {
            enter_face::TAPPED
        } else {
            0
        };
        if back {
            // CR 712.11a: only a double-faced card (CR 712.1: transforming or
            // modal) may enter transformed or converted; any other card stays
            // in its current zone. CR 712.11b, 701.27j, 701.28h: nor does one
            // whose back face is an instant or sorcery enter, and from the
            // stack it goes to its owner's graveyard instead.
            if !matches!(
                self.work.derive.prog.layout(sl.card),
                layout::TRANSFORMING | layout::MODAL
            ) {
                return Ok(());
            }
            let row = self.prog_face(sl.card, 1);
            if row == Face::default() {
                return Ok(());
            }
            if row.types & SPELL_TYPES != 0 {
                if sl.zone != zone::stack(n) {
                    return Ok(());
                }
                let gy = zone::graveyard(usize::from(sl.owner()));
                let ev = Event::zone_move(0, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
                self.stage(ev, pc)?;
                return self.moved::<J, L, G>(g, d, log, a, o, pc);
            }
            face |= enter_face::TRANSFORMED | 1;
        }
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect)
            .with_seat(seat)
            .with_b(face);
        self.stage(ev, pc)?;
        if departed {
            return Ok(());
        }
        // CR 310.9a, 310.12a: a battle put onto the battlefield enters with its
        // protector designated (controller for non-Siege; sole live opponent for
        // Siege; 2+ opponents are chosen by SBA 704.5x before priority).
        let face_idx = u8::from(back);
        if self.prog_face(sl.card, face_idx).types & gx_view::sba_cand::ty::BATTLE != 0 {
            let siege_id = self.work.derive.prog.siege_subtype();
            let siege = siege_id != 0
                && self
                    .work
                    .derive
                    .prog
                    .subtypes(sl.card, face_idx)
                    .contains(&siege_id);
            let prot = if !siege {
                Some(seat)
            } else {
                let n = super::seats(g).min(8);
                let left = g.regions().header.seat_fields.get(4).copied().unwrap_or(0);
                let live = (((1u16 << n) - 1) as u8) & !left;
                let opps = live & !(1u8 << seat);
                (opps.count_ones() == 1).then(|| opps.trailing_zeros() as u8)
            };
            if let Some(p) = prot {
                self.stage(
                    crate::control::resolve::battle::entering_protector(o, p),
                    pc,
                )?;
            }
        }
        self.moved::<J, L, G>(g, d, log, a, o, pc)
    }
}
