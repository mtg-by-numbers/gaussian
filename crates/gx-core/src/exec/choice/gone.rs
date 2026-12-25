//! `gx-core::exec::choice::gone`: "you may tap it" once it has left (CR 608.2d, 701.26a, 400.7).
//!
//! A player can't choose what is impossible, and only a permanent can be tapped or untapped. So a `CHOOSE_MAY` whose
//! yes begins with the `TAP` or `UNTAP` of an object that is no longer the permanent it was is not asked, and its
//! register reads no.
//!
//! Cost: one op decoded for each "you may", and one slot read for each that begins with a tap.

use gx_prog::op::{Arg, Instr, Opcode};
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

    /// CR 121.3: if an effect says a player can't draw cards and another offers
    /// them the choice to draw a card, that player can't choose to do so.
    /// Zero work when no `DRAW` opens the guarded body or the program has no
    /// replacement effects.
    pub(super) fn skip_cant_draw<G: EmitStore + Source>(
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
        let Some(seat) = self.guarded_draw_seat(g, routine, reg, pc) else {
            return false;
        };
        self.seat_cant_draw(g, d, seat)
    }

    fn guarded_draw_seat<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        reg: Arg,
        pc: u16,
    ) -> Option<u8> {
        let op = |at: u16| Instr::decode(*routine.ops.get(usize::from(at))?).ok();
        let body = pc.saturating_add(1);
        let [r, Arg::Imm(end), _] = op(body).filter(|i| i.op == Opcode::JumpIfNot)?.args else {
            return None;
        };
        if r != reg {
            return None;
        }
        let mut loaded = [None; 16];
        for at in body.saturating_add(1)..end {
            let ins = op(at)?;
            match ins.op {
                Opcode::OnceMark => {}
                Opcode::Load => {
                    if let Arg::Reg(dst) = ins.args[0]
                        && let Some(slot) = loaded.get_mut(usize::from(dst))
                    {
                        *slot = Some(u32::from(Self::imm(ins.args[1])));
                    }
                }
                Opcode::Draw => {
                    let read = |arg: Arg| -> Option<u32> {
                        if let Arg::Reg(r) = arg
                            && let Some(Some(v)) = loaded.get(usize::from(r))
                        {
                            return Some(*v);
                        }
                        self.val(routine, arg, at, ins.op).ok().flatten()
                    };
                    let s = read(ins.args[0])?;
                    let n = amount(read(ins.args[1])?);
                    let seats = g.regions().n;
                    return (n > 0 && (s as usize) < seats).then_some(s as u8);
                }
                _ => return None,
            }
        }
        None
    }

    #[cold]
    #[inline(never)]
    fn seat_cant_draw<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        seat: u8,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let pcx = &mut self.work.derive;
        if repl_index::refresh_only(&*g, d, &pcx.prog, &mut pcx.work).is_err() {
            return false;
        }
        let Ok(idx) = repl_index::read(&*d) else {
            return false;
        };
        if !idx.has_cant(K::Draw) {
            return false;
        }
        let ev = Event::draw(0, seat, 0);
        let cand =
            crate::replace::probe(g, pcx.prog, &idx, &d.view(), &ev, &repl_index::EMPTY, &[]);
        !repl_index::is_empty(&cand) && crate::replace::narrow(&idx, &cand).1
    }
}
