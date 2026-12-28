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

use super::super::counters::movable_counters;
use super::super::obj_ops::live_existing;
use super::super::{Exec, Routine, amount};

/// The one op of the kind `does` that a yes to the `CHOOSE_MAY reg, seat` at `pc` does, by its place: beside it are
/// only what reads whether it happened, the tests and the `REFLEX` of "when you do" (`gx-compile::routine::reflexive`).
/// `None` when a yes does anything else, so that the question stands.
fn guarded(
    routine: &Routine<'_>,
    reg: Arg,
    pc: u16,
    does: impl Fn(Opcode) -> bool,
) -> Option<(u16, Instr)> {
    let op = |at: u16| Instr::decode(*routine.ops.get(usize::from(at))?).ok();
    let body = pc.saturating_add(1);
    let [r, Arg::Imm(end), _] = op(body).filter(|i| i.op == Opcode::JumpIfNot)?.args else {
        return None;
    };
    let mut done = None;
    for at in (body.saturating_add(1)..end).take_while(|_| r == reg) {
        let ins = op(at)?;
        match ins.op {
            x if does(x) && done.is_none() => done = Some((at, ins)),
            Opcode::Test => {}
            Opcode::Mul | Opcode::JumpIf | Opcode::Jump | Opcode::Reflex if done.is_some() => {}
            _ => return None,
        }
    }
    done
}

impl Exec<'_> {
    /// The kinds of counter in `kinds` that the pick of a kind into `reg` at `pc` can't take, a bit for each of the
    /// first eight: the instruction that reads the pick would put one where it can't be put (CR 608.2d, 614.17b). No
    /// card bans a kind of a higher id alone, and the kinds stand in the order of their ids. All of them, where the
    /// pick is to move and can't: the object it would go to is gone (CR 122.5).
    #[cold]
    #[inline(never)]
    pub(super) fn barred_kinds<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (pc, reg): (u16, u8),
        kinds: &[u8],
    ) -> u8
    where
        G::Derived: Buffer,
    {
        let picked =
            |w: Arg| matches!(w, Arg::Imm(i) if gx_prog::op::counter_in(i & 0xff) == Some(reg));
        let next = routine.ops.get(usize::from(pc) + 1);
        let onto = match next.and_then(|&w| Instr::decode(w).ok()) {
            Some(i) if i.op == Opcode::MoveCounters && picked(i.args[2]) => {
                // Engine point (CR 608.2d): wrong, a kind is asked for though none can move.
                if !gx_state::mutant::on("kind-asked-for-a-gone-destination")
                    && !self.moves_any(g, routine, &i, pc, kinds)
                {
                    return u8::MAX;
                }
                Some((i.args[1], i.op))
            }
            Some(i) if i.op == Opcode::AddCounters && picked(i.args[1]) => Some((i.args[0], i.op)),
            _ => None,
        };
        // Engine point (CR 608.2d): wrong, counters that can't be put are offered.
        let wrong = gx_state::mutant::on("barred-kinds-offered");
        let bans = self.work.derive.prog.has_cant_move() && !wrong;
        let Some((onto, op)) = onto.filter(|_| bans) else {
            return 0;
        };
        let Ok(Some(to)) = self.val(routine, onto, pc, op) else {
            return 0;
        };
        (kinds.iter().take(8).enumerate()).fold(0, |out, (i, &k)| {
            let ev = self.put_event(to, u32::from(k) | 1 << 8);
            out | u8::from(self.barred(g, d, &ev)) << i
        })
    }

    /// Whether `mv`, a move of a counter of one of `kinds`, could move one (CR 122.5).
    fn moves_any<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        mv: &Instr,
        pc: u16,
        kinds: &[u8],
    ) -> bool {
        let at = |a: Arg| self.val(routine, a, pc, mv.op).ok().flatten();
        let (Some(from), Some(to), Some(&k)) = (at(mv.args[0]), at(mv.args[1]), kinds.first())
        else {
            return false;
        };
        movable_counters(g, from, to, k, 1) != 0
    }

    /// Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` could only put counters where they can't be put (CR 608.2d,
    /// 614.17b): nobody is asked, and the register reads no.
    pub(super) fn skip_barred_put<G: EmitStore + Source>(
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
        if !self.work.derive.prog.has_cant_move() {
            return false;
        }
        let body = pc.saturating_add(1);
        let jump = routine.ops.get(usize::from(body));
        match jump.and_then(|&w| Instr::decode(w).ok()) {
            Some(i) if i.op == Opcode::JumpIfNot && i.args[0] == reg => {
                let (regs, back) = (self.regs, self.pc);
                self.pc = body.saturating_add(1);
                let barred = self.only_barred_puts(g, d, routine, Self::imm(i.args[1]));
                (self.regs, self.pc) = (regs, back);
                barred.is_some()
            }
            _ => false,
        }
    }

    /// `Some` when the ops from the `pc` on, up to `end`, come to counters that can't be put before anything else: on one
    /// object, or in one batch on each of a set, of which no member can take one. What stands behind them is done "if
    /// you do"; only more counters on the same object are a part of the one instruction. It writes the registers.
    /// So one yes to counters on two targets has to put them in one batch.
    #[cold]
    #[inline(never)]
    fn only_barred_puts<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        end: u16,
    ) -> Option<()>
    where
        G::Derived: Buffer,
    {
        let op = |at: u16| Instr::decode(*routine.ops.get(usize::from(at))?).ok();
        let (mut batch, mut barred) = (false, false);
        // Every loop over objects ends; the bound is for a routine that jumps back for another reason.
        for _ in 0..u16::MAX {
            let at = self.pc;
            let ins = op(at).filter(|_| at < end)?;
            self.pc = at.wrapping_add(1);
            match ins.op {
                Opcode::AddCounters => {
                    if !self.barred_put(g, d, routine, &ins, at) {
                        return None;
                    }
                    let same = |i: Instr| i.op == ins.op && i.args[0] == ins.args[0];
                    if !batch {
                        let more = (at.saturating_add(1)..end).filter_map(op).any(same);
                        return (!more).then_some(());
                    }
                    barred = true;
                }
                Opcode::BatchOpen if !batch => batch = true,
                Opcode::BatchClose => return barred.then_some(()),
                _ => self.read_op(g, d, routine, &ins, at)?,
            }
        }
        None
    }

    /// The options of the `CHOOSE_VALUE` at `pc` among `n` lists that begin with counters that can't be put, a bit for
    /// each (CR 608.2d, 614.17b). The lists stand below the op as `gx-compile::routine::choose_among` writes them: each
    /// but the last behind the jump over it.
    #[cold]
    #[inline(never)]
    pub(super) fn barred_options<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (pc, n): (u16, u8),
    ) -> u32
    where
        G::Derived: Buffer,
    {
        let op = |at: u16| Instr::decode(*routine.ops.get(usize::from(at))?).ok();
        let (mut at, mut out) = (pc.saturating_add(1), 0);
        for i in 0..n {
            let mut next = at;
            if i + 1 < n {
                at = at.saturating_add(u16::from(i > 0));
                let jump = op(at).filter(|j| matches!(j.op, Opcode::JumpIf | Opcode::JumpIfNot));
                let Some(Arg::Imm(over)) = jump.map(|j| j.args[1]) else {
                    break;
                };
                (at, next) = (at.saturating_add(1), over);
            }
            if op(at).is_some_and(|ins| self.barred_put(g, d, routine, &ins, pc)) {
                out |= 1 << i;
            }
            at = next;
        }
        out
    }

    /// Whether `ins` puts counters of one kind on one object or player that can't have them now (CR 614.17c).
    fn barred_put<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        // Engine point (CR 608.2d): wrong, counters that can't be put are offered.
        if ins.op != Opcode::AddCounters || gx_state::mutant::on("barred-counters-offered") {
            return false;
        }
        let Arg::Imm(id @ 1..=0xff) = ins.args[1] else {
            return false;
        };
        let Ok(Some(to)) = self.val(routine, ins.args[0], pc, ins.op) else {
            return false;
        };
        let ev = self.put_event(to, u32::from(id) | 1 << 8);
        self.barred(g, d, &ev)
    }

    /// Whether `ev` can't happen now (CR 614.17c); an index that can't be read says no.
    pub(in crate::exec) fn barred<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        ev: &Event,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        crate::replace::barred(g, d, &mut self.work.derive, (ev, &[])).unwrap_or(false)
    }

    /// Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` could only tap or untap one object, and that object is not on
    /// the battlefield ([`guarded`]).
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
        let taps = |op| matches!(op, Opcode::Tap | Opcode::Untap);
        let Some((at, ins)) = guarded(routine, reg, pc, taps) else {
            return false;
        };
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
        if !self.may_stop(g, d, kind) {
            return false;
        }
        let (regs, back) = (self.regs, self.pc);
        self.pc = at;
        let first = self.first_event(g, d, routine, end);
        (self.regs, self.pc) = (regs, back);
        first.is_some_and(|ev| self.barred(g, d, &ev))
    }

    /// Whether some effect in play says that events of `kind` can't happen, whatever it asks of them.
    fn may_stop<G: EmitStore + Source>(&mut self, g: &mut G, d: &mut G::Derived, kind: K) -> bool
    where
        G::Derived: Buffer,
    {
        let pcx = &mut self.work.derive;
        repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).is_ok()
            && repl_index::read(&*d).is_ok_and(|idx| idx.has_cant(kind))
    }

    /// The numbers of cards from 1 to `n - 1` that `seat` may not draw now, a bit for each (CR 121.2b,
    /// 121.3): what a choice of how many to draw leaves out.
    #[cold]
    #[inline(never)]
    pub(super) fn barred_draws<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (seat, n): (u8, u8),
    ) -> u32
    where
        G::Derived: Buffer,
    {
        if !self.work.derive.prog.has_repl_defs() || !self.may_stop(g, d, K::Draw) {
            return 0;
        }
        let several = |i: u8| Event::draw(0, seat, 0).with_c(u32::from(i) - 1);
        (1..n)
            .filter(|&i| self.barred(g, d, &several(i)))
            .fold(0, |m, i| m | 1 << i)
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
                    // `c` tells a choice to draw several from one card (CR 121.2b).
                    Opcode::Draw => Event::draw(0, seat, 0).with_c(n.saturating_sub(1)),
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
            Opcode::Follow => self.follow_step(g, ins, pc).ok()?,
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
            | Opcode::Follow
            | Opcode::Count
            | Opcode::Get
            | Opcode::Next
    )
}
