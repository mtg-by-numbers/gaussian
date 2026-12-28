//! `gx-core::exec::choice::gone`: "you may tap it" once it has left, and "you may draw a card" or "you may gain life"
//! for a player who can't (CR 608.2d, 701.26a, 400.7, 118.12, 119.7, 121.3).
//!
//! A player can't choose what is impossible, and only a permanent can be tapped or untapped. So a `CHOOSE_MAY` whose
//! yes begins with the `TAP` or `UNTAP` of an object that is no longer the permanent it was is not asked, and its
//! register reads no.
//!
//! Cost: one op decoded for each "you may", and one slot read for each that begins with a tap.

use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;
use gx_view::derive::{Buffer, Source};
use gx_view::repl_index;

use super::super::obj_ops::live_existing;
use super::super::{Exec, Routine, amount};

impl Exec<'_> {
    /// Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` could only tap or untap one object, and that object is not on
    /// the battlefield. The guarded ops are the one `TAP` or `UNTAP`, and what reads whether it happened: the tests and
    /// the `REFLEX` of "when you do" (`gx-compile::routine::reflexive`). Any other op is something a yes does, so the
    /// question stands.
    pub(super) fn skip_tap_of_gone<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        reg: Arg,
        pc: u16,
    ) -> bool {
        // Engine point (CR 608.2d): wrong, the player is asked about a permanent that has left.
        if gx_state::mutant::on("may-tap-of-gone-asked") {
            return false;
        }
        let op = |at: u16| {
            let w = *routine.ops.get(usize::from(at))?;
            Instr::decode(w).ok()
        };
        let body = pc.saturating_add(1);
        let Some([r, Arg::Imm(end), _]) = op(body)
            .filter(|i| i.op == Opcode::JumpIfNot)
            .map(|i| i.args)
        else {
            return false;
        };
        if r != reg {
            return false;
        }
        let mut tap = None;
        for at in body.saturating_add(1)..end {
            let Some(ins) = op(at) else { return false };
            match ins.op {
                Opcode::Tap | Opcode::Untap if tap.is_none() => tap = Some((at, ins)),
                Opcode::Test => {}
                Opcode::Mul | Opcode::JumpIf | Opcode::Jump | Opcode::Reflex if tap.is_some() => {}
                _ => return false,
            }
        }
        let Some((at, ins)) = tap else { return false };
        let Ok(object) = self.val(routine, ins.args[0], at, ins.op) else {
            return false;
        };
        let bf = zone::battlefield(g.regions().n);
        !object
            .and_then(|v| live_existing(g, v))
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| s.zone == bf)
    }

    /// CR 118.12, 119.7, 121.3: a player who can't draw cards or can't gain life can't choose to do so, also when it is
    /// the cost of "if you do". Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` begins with a `DRAW` or a
    /// `GAIN_LIFE` that an effect stops; ops that only read, for the amount, may stand before it. A draw of no card and
    /// a gain of 0 life are no event that could be stopped (CR 119.9), so they can be chosen.
    ///
    /// Cost: the ops up to the first that does something, decoded once; no more in a program without replacement
    /// effects or while nothing stops that event.
    pub(super) fn skip_stopped<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        reg: Arg,
        pc: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        if !self.work.derive.prog.has_repl_defs() {
            return false;
        }
        let op = |at: u16| Instr::decode(*routine.ops.get(usize::from(at))?).ok();
        let body = pc.saturating_add(1);
        let Some([r, Arg::Imm(end), _]) = op(body)
            .filter(|i| i.op == Opcode::JumpIfNot)
            .map(|i| i.args)
        else {
            return false;
        };
        let first = (body.saturating_add(1)..end)
            .map_while(op)
            .find(|i| !only_reads(i.op));
        let kind = match first.map(|i| i.op) {
            Some(Opcode::Draw) => K::Draw,
            // Engine point (CR 118.12, 119.7): wrong, the gain is offered to a player who can't gain life.
            Some(Opcode::GainLife) if !gx_state::mutant::on("stopped-gain-offered") => K::GainLife,
            _ => return false,
        };
        r == reg && self.stopped(g, d, routine, (body.saturating_add(1), end), kind)
    }

    /// Whether the first event of the ops `at..end` is a `kind` that can't happen. The ops before it run on a copy of the
    /// registers; they change nothing else.
    #[cold]
    #[inline(never)]
    fn stopped<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (at, end): (u16, u16),
        kind: K,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let pcx = &mut self.work.derive;
        if repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).is_err()
            || !repl_index::read(&*d).is_ok_and(|idx| idx.has_cant(kind))
        {
            return false;
        }
        let (regs, back) = (self.regs, self.pc);
        self.pc = at;
        let first = self.first_event(g, d, routine, end);
        (self.regs, self.pc) = (regs, back);
        let Some(ev) = first else { return false };
        let pcx = &mut self.work.derive;
        // The reads may have refreshed a view.
        if repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).is_err() {
            return false;
        }
        let Ok(idx) = repl_index::read(&*d) else {
            return false;
        };
        let cand =
            crate::replace::probe(g, pcx.prog, &idx, &d.view(), &ev, &repl_index::EMPTY, &[]);
        !repl_index::is_empty(&cand) && crate::replace::narrow(&idx, &cand).1
    }

    /// The `DRAW` or `GAIN_LIFE` that the ops from the `pc` on come to before `end`, as its event; `None` when they do
    /// something else first or its amount is 0.
    fn first_event<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        end: u16,
    ) -> Option<Event>
    where
        G::Derived: Buffer,
    {
        // Every loop over objects ends; the bound is for a routine that jumps back for another reason.
        for _ in 0..u16::MAX {
            let at = self.pc;
            let ins =
                Instr::decode(*routine.ops.get(usize::from(at)).filter(|_| at < end)?).ok()?;
            let (op, [a, b, _]) = (ins.op, ins.args);
            if matches!(op, Opcode::Draw | Opcode::GainLife) {
                let seat = Self::seat(g, self.val(routine, a, at, op).ok()??, at, op).ok()?;
                let n = amount(self.val(routine, b, at, op).ok()??);
                let ev = match op {
                    Opcode::Draw => Event::draw(0, seat, 0),
                    _ => Event::gain_life(0, seat, n, self.ctx_of(Ctx::Source)),
                };
                return (n > 0).then_some(ev);
            }
            self.pc = at.wrapping_add(1);
            self.read_op(g, d, routine, &ins, at)?;
        }
        None
    }

    /// Runs one op that [`only_reads`]; `None` for any other and for one that can't be read now.
    fn read_op<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Option<()>
    where
        G::Derived: Buffer,
    {
        let (op, [a, b, c]) = (ins.op, ins.args);
        match op {
            // The mark of "do this only once each turn" stands for a yes and is no event of the game.
            Opcode::OnceMark => {}
            Opcode::Jump => self.pc = Self::imm(a),
            Opcode::JumpIf | Opcode::JumpIfNot => {
                if (self.val(routine, a, pc, op).ok()?? != 0) == (op == Opcode::JumpIf) {
                    self.pc = Self::imm(b);
                }
            }
            Opcode::Load => match self.val(routine, b, pc, op).ok()? {
                Some(x) => self.set(a, x),
                None => self.kill(a),
            },
            Opcode::CountCounters => self.count_counters(g, routine, ins, pc).ok()?,
            Opcode::GetTally => self.get_tally(g, routine, ins, pc).ok()?,
            Opcode::ForEachObj | Opcode::Count | Opcode::Get => {
                self.each_step(g, d, routine, ins, pc).ok()?
            }
            Opcode::Next => {
                let (head, at) = Self::each_head(routine, ins)?;
                self.next_each(g, d, routine, &head, at, pc).ok()?
            }
            _ if only_reads(op) => self.arith_op(routine, op, [a, b, c], pc).ok()?,
            _ => return None,
        }
        Some(())
    }
}

/// Whether an op writes only registers, or the mark of a yes, and so may stand before the first thing a yes does.
fn only_reads(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::OnceMark
            | Opcode::Jump
            | Opcode::JumpIf
            | Opcode::JumpIfNot
            | Opcode::Load
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Div
            | Opcode::DivUp
            | Opcode::Min
            | Opcode::Max
            | Opcode::Eq
            | Opcode::Ne
            | Opcode::Lt
            | Opcode::Le
            | Opcode::CountCounters
            | Opcode::GetTally
            | Opcode::ForEachObj
            | Opcode::Count
            | Opcode::Get
            | Opcode::Next
    )
}
