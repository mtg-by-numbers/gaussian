//! `gx-core::exec::choice::gone`: "you may draw a card" or "you may gain life" for a player who can't, and
//! counters that can't be put or taken (CR 608.2d, 118.12, 119.7, 121.3, 614.17b).
//!
//! A player can't choose what is impossible. What the state of the objects a text names makes impossible (a tap of a
//! permanent that has left) the compiled text asks itself (`gx-compile::routine::flow::may::needs`).

use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;
use gx_view::ce::part::attach;
use gx_view::derive::{Buffer, Source};
use gx_view::repl_index;

use super::super::counters::movable_counters;
use super::super::library::put_enter_spec;
use super::super::{Exec, Onto, Routine, amount};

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
            out | u8::from(!self.may_be_put(g, d, to, k)) << i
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

    /// Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` could only put counters where they can't
    /// be put, or put cards onto the battlefield that can't enter (CR 608.2d, 101.2, 614.17):
    /// nobody is asked, and the register reads no.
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

    /// `Some` when the ops from the `pc` on, up to `end`, come only to counters that can't be put
    /// or cards that can't enter before anything else: on one object, or in one batch on each of a
    /// set, of which no member can do it. For counters, what stands behind a single non-batch put
    /// is done "if you do"; for battlefield puts, every op up to `end` must be a barred put or a
    /// rider on one. It writes the registers.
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
        let (mut batch, mut barred, mut enter_obj) = (false, false, None);
        // Every loop over objects ends; the bound is for a routine that jumps back for another reason.
        for _ in 0..u16::MAX {
            let at = self.pc;
            if at >= end {
                return barred.then_some(());
            }
            let ins = op(at)?;
            self.pc = at.wrapping_add(1);
            if is_enter_rider(&ins, enter_obj) {
                continue;
            }
            match ins.op {
                Opcode::AddCounters => {
                    if self.barred_put(g, d, routine, &ins, at) != Some(true) {
                        return None;
                    }
                    if !batch {
                        return (!has_more_counters(
                            routine,
                            at.saturating_add(1),
                            end,
                            ins.args[0],
                        ))
                        .then_some(());
                    }
                    barred = true;
                }
                Opcode::PutOntoBattlefield | Opcode::PutAttached => {
                    match self.barred_put(g, d, routine, &ins, at) {
                        Some(true) => {
                            barred = true;
                            enter_obj = Some(ins.args[0]);
                        }
                        None => {}
                        Some(false) => return None,
                    }
                }
                Opcode::BatchOpen if !batch => batch = true,
                Opcode::BatchClose if enter_obj.is_some() => batch = false,
                Opcode::BatchClose => return barred.then_some(()),
                _ => self.read_op(g, d, routine, &ins, at)?,
            }
        }
        None
    }

    /// The options of the `CHOOSE_VALUE` at `pc` among `n` lists that begin with counters that can't
    /// be put or a card that can't enter the battlefield, a bit for each (CR 608.2d, 101.2, 614.17).
    /// The lists stand below the op as `gx-compile::routine::choose_among` writes them: each but the
    /// last behind the jump over it.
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
        let mut done = routine.ops.len() as u16;
        for i in 0..n {
            let mut next = done;
            if i + 1 < n {
                at = at.saturating_add(u16::from(i > 0));
                let jump = op(at).filter(|j| matches!(j.op, Opcode::JumpIf | Opcode::JumpIfNot));
                let Some(Arg::Imm(over)) = jump.map(|j| j.args[1]) else {
                    break;
                };
                (at, next) = (at.saturating_add(1), over);
                if i == 0
                    && let Some(j) = next.checked_sub(1).and_then(op)
                    && j.op == Opcode::Jump
                {
                    done = Self::imm(j.args[0]);
                }
            }
            if self.option_barred(g, d, routine, (at, next)) {
                out |= 1 << i;
            }
            at = next;
        }
        out
    }

    /// Whether the option arm `at..next` begins with a barred counter put or consists only of
    /// barred battlefield puts and their riders.
    fn option_barred<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (at, next): (u16, u16),
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let first = routine
            .ops
            .get(usize::from(at))
            .and_then(|&w| Instr::decode(w).ok());
        if first.is_some_and(|ins| self.barred_put(g, d, routine, &ins, at) == Some(true)) {
            return true;
        }
        let (regs, back) = (self.regs, self.pc);
        self.pc = at;
        let yes = self.only_barred_puts(g, d, routine, next).is_some();
        (self.regs, self.pc) = (regs, back);
        yes
    }

    /// Whether `ins` puts counters on an object or player that can't have them, or puts a live card
    /// onto the battlefield that can't enter (CR 608.2d, 101.2, 614.17). Returns `None` for a
    /// battlefield put whose object is gone or already on the battlefield (a no-op inside a batch).
    fn barred_put<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Option<bool>
    where
        G::Derived: Buffer,
    {
        match ins.op {
            Opcode::AddCounters => {
                // Engine point (CR 608.2d): wrong, counters that can't be put are offered.
                if !self.work.derive.prog.has_cant_move()
                    || gx_state::mutant::on("barred-counters-offered")
                {
                    return Some(false);
                }
                let Arg::Imm(id @ 1..=0xff) = ins.args[1] else {
                    return Some(false);
                };
                let Ok(Some(to)) = self.val(routine, ins.args[0], pc, ins.op) else {
                    return Some(false);
                };
                Some(!self.may_be_put(g, d, to, id as u8))
            }
            _ if let Some((seat_arg, flags)) = put_enter_spec(ins) => {
                // Without a card that keeps one out, only an Aura card can be barred (CR 303.4g).
                let cant = self.work.derive.prog.has_cant_enter();
                let obj = self.val(routine, ins.args[0], pc, ins.op).ok()?;
                let si = obj.and_then(|o| self.find_for_action(g, o));
                let sl = si.and_then(|si| g.regions().slots.get(si).copied());
                let aura = sl.is_some_and(|sl| {
                    self.work.derive.prog.face(sl.card, sl.face).attach == attach::AURA
                });
                if !cant && !aura {
                    return Some(false);
                }
                let (si, sl) = (si?, sl?);
                if sl.zone == zone::battlefield(g.regions().n) {
                    return None;
                }
                let s = self.val(routine, seat_arg, pc, ins.op).ok()??;
                let (s, flags) = super::super::library::put_seat_flags(ins.op, s, flags);
                let seat = Self::put_seat(g, s, sl.owner(), flags, pc).ok()?;
                let onto = if ins.op == Opcode::PutAttached {
                    Onto::Host(self.val(routine, ins.args[2], pc, ins.op).ok()?)
                } else {
                    Onto::Any
                };
                let who = (si, seat, flags);
                Some(
                    super::super::entering_barred(g, d, &mut self.work.derive, who, onto)
                        .unwrap_or(false),
                )
            }
            _ => Some(false),
        }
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
        let (ins, at) = self.first_deed(g, d, routine, end)?;
        let (op, [a, b, _]) = (ins.op, ins.args);
        if !matches!(op, Opcode::Draw | Opcode::GainLife) {
            return None;
        }
        let seat = Self::seat(g, self.val(routine, a, at, op).ok()??, at, op).ok()?;
        let n = amount(self.val(routine, b, at, op).ok()??);
        let ev = match op {
            // `c` tells a choice to draw several from one card (CR 121.2b).
            Opcode::Draw => Event::draw(0, seat, 0).with_c(n.saturating_sub(1)),
            _ => Event::gain_life(0, seat, n, self.ctx_of(Ctx::Source)),
        };
        (n > 0).then_some(ev)
    }

    /// The first op from the `pc` on, before `end`, that does something, and where it stands; the ones before it are
    /// carried out, for they only read. `None` when there is none, or one of those can't be read now.
    pub(super) fn first_deed<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        end: u16,
    ) -> Option<(Instr, u16)>
    where
        G::Derived: Buffer,
    {
        // Every loop over objects ends; the bound is for a routine that jumps back for another reason.
        for _ in 0..u16::MAX {
            let at = self.pc;
            let ins =
                Instr::decode(*routine.ops.get(usize::from(at)).filter(|_| at < end)?).ok()?;
            if !only_reads(ins.op) {
                return Some((ins, at));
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
            Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::Count | Opcode::Get => {
                self.each_step(g, d, routine, ins, pc).ok()?
            }
            Opcode::ForEachIn => self.for_each_in(g, ins, pc).ok()?,
            Opcode::Follow => self.follow_step(g, ins, pc).ok()?,
            Opcode::Next => {
                if let Some((head, at)) = Self::each_head(routine, ins) {
                    self.next_each(g, d, routine, &head, at, pc).ok()?;
                } else {
                    self.next_in(g, routine, ins, pc).ok()?;
                }
            }
            _ if only_reads(op) => self.arith_op(routine, op, [a, b, c], pc).ok()?,
            _ => return None,
        }
        Some(())
    }
}

/// Whether an op writes only registers, or the mark of a yes, and so may stand before the first thing a yes does.
pub(super) fn only_reads(op: Opcode) -> bool {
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
            | Opcode::ForEachSeat
            | Opcode::ForEachIn
            | Opcode::Follow
            | Opcode::Count
            | Opcode::Get
            | Opcode::Next
    )
}

/// Whether `ins` is a rider attached to the barred battlefield entry of `enter_obj`.
fn is_enter_rider(ins: &Instr, enter_obj: Option<Arg>) -> bool {
    match ins.op {
        Opcode::AddCounters => {
            enter_obj == Some(ins.args[0])
                && Exec::imm(ins.args[1]) & super::super::ENTERING_COUNTER != 0
        }
        Opcode::AddEffect => enter_obj == Some(ins.args[1]),
        Opcode::CollectNext => true,
        Opcode::Designate => {
            enter_obj == Some(ins.args[0])
                && Exec::imm(ins.args[1]) as u8 == gx_prog::enter::DESIGNATE_ENTERS_WHEN
        }
        Opcode::EnterAttacking => enter_obj.is_some() || matches!(ins.args[2], Arg::Imm(_)),
        Opcode::Reselect => enter_obj.is_some(),
        _ => false,
    }
}

/// Whether `routine` has another `ADD_COUNTERS` on `obj` in `from..end`.
fn has_more_counters(routine: &Routine<'_>, from: u16, end: u16, obj: Arg) -> bool {
    (from..end)
        .filter_map(|at| Instr::decode(*routine.ops.get(usize::from(at))?).ok())
        .any(|i| i.op == Opcode::AddCounters && i.args[0] == obj)
}
