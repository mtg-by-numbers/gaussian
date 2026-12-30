//! `gx-core::exec::choice::barred`: "you may search your library" for a player who can't search one (CR 101.2,
//! 608.2d): nobody is asked, and the answer is no.
//!
//! Cost: in a program with player rules, a look at the op behind each such question; the ops up to a search are read
//! only when it is one.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::player_rule::kind::CANT_SEARCH;
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, Routine, derive_err};

impl Exec<'_> {
    /// Whether a rule of `kind` is about `seat` now: something it can't do (CR 101.2).
    pub(in crate::exec) fn cant<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        about: (u8, u8),
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let prog = self.work.derive.prog;
        if !prog.has_player_rules() {
            return Ok(false);
        }
        (self.work.derive.pull(&*g, d, ViewId::Chars)).map_err(derive_err(pc))?;
        Ok(crate::control::player_rules::binds(
            prog,
            g,
            &d.view(),
            about,
        ))
    }

    /// Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` begins with a search of a library by a player who can't
    /// search one. A yes to a text that names other zones too is still a search of those; but where the question is
    /// about the library alone, as the `JUMP_IF` behind it tells (`gx-compile::routine::library::zones`), it is none.
    pub(super) fn skip_barred_search<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        reg: Arg,
        chooser: u8,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        // Engine point (CR 101.2, 608.2d): wrong, the search is offered.
        let offered = gx_state::mutant::on("barred-search-offered");
        if !self.work.derive.prog.has_player_rules() || offered {
            return Ok(false);
        }
        let body = pc.saturating_add(1);
        let jump = (routine.ops.get(usize::from(body))).and_then(|&w| Instr::decode(w).ok());
        let (from, end, library) = match jump.map(|i| (i.op, i.args)) {
            Some((Opcode::JumpIfNot, [r, Arg::Imm(end), _])) if r == reg => {
                (body.saturating_add(1), end, false)
            }
            Some((Opcode::JumpIf, [r, Arg::Imm(to), _])) if r == reg => (to, u16::MAX, true),
            _ => return Ok(false),
        };
        let (regs, back) = (self.regs, self.pc);
        self.pc = from;
        let deed = self.first_deed(g, d, routine, end);
        let who = match deed {
            Some((ins, at)) if ins.op == Opcode::Search => self.searcher(g, routine, &ins, at),
            None if !library && end < u16::MAX => next_loop_search(routine, end, chooser),
            _ => None,
        };
        (self.regs, self.pc) = (regs, back);
        match who {
            Some((seat, others)) if library || !others => self.cant(g, d, (seat, CANT_SEARCH), pc),
            _ => Ok(false),
        }
    }
}

/// When a `CHOOSE_MAY` inside a `FOR_EACH_SEAT` loop only records the seat into a kept-players
/// mask (`first_deed` is `None`) and the immediately following `FOR_EACH_SEAT` loop begins with
/// a library `SEARCH` by the looped seat (CR 101.2, 608.2d), returns `(chooser, false)`.
fn next_loop_search(routine: &Routine<'_>, end: u16, chooser: u8) -> Option<(u8, bool)> {
    let at = |i: u16| {
        routine
            .ops
            .get(usize::from(i))
            .and_then(|&w| Instr::decode(w).ok())
    };
    let next = at(end).filter(|i| i.op == Opcode::Next)?;
    let Arg::Imm(head1) = next.args[0] else {
        return None;
    };
    at(head1).filter(|i| i.op == Opcode::ForEachSeat)?;
    let quiet = |op: Opcode| super::gone::only_reads(op) || op == Opcode::SetOp;
    let mut loop2 = end.checked_add(1)?;
    while let Some(ins) = at(loop2) {
        if ins.op == Opcode::ForEachSeat {
            break;
        }
        if !quiet(ins.op) {
            return None;
        }
        loop2 = loop2.checked_add(1)?;
    }
    let fe2 = at(loop2).filter(|i| i.op == Opcode::ForEachSeat)?;
    let [seat2, _, Arg::Imm(end2)] = fe2.args else {
        return None;
    };
    let first = (loop2.saturating_add(1)..end2)
        .map_while(at)
        .find(|i| !quiet(i.op))?;
    if first.op == Opcode::Search && first.args[2] == seat2 {
        return Some((chooser, false));
    }
    None
}
