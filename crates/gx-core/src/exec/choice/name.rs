//! `gx-core::exec::choice::name`: `CHOOSE_VALUE` for a card name (CR 201.4,
//! CR 101.3, CR 608.2d, CR 800.4a).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! `CHOOSE_VALUE dst, #n, seat`, `n` from `gx_prog::op::choose::name_choice` (0: any name), zeroes `dst` and stops the run with
//! [`ExecError::Choose`] of kind [`kind::NAME`] at the op after it. Choice
//! kinds: a card name, of a rule (CR 201.4a), `#1`, a creature type, `#2`, one but a given type, and `#3`, a number (`super::option`); any
//! other Choice immediate below `OPTION_BASE` is [`ExecError::Operand`]. Inside an open batch it refuses with
//! [`ExecError::BatchNested`] (D4). A dead seat register skips cleanly with
//! `dst = 0` (CR 608.2b).
//!
//! [`name_resolve`] suspends the `Resolve` frame at `pc` and pushes a
//! `kind::NAME` `Choose` frame whose answer (`choosable_names()[idx]`) is
//! delivered into `dst`; with zero choosable names no frame is pushed and
//! `dst` stays 0 (CR 101.3).
//!
//! `CHOOSE_VALUE dst, #CHOICE_TYPE, seat` (`gx_prog::op::CHOICE_TYPE`) is a
//! creature type chosen as the spell or ability resolves (CR 608.2d,
//! 205.3m): the same suspension with a `kind::TYPE` frame, whose answer
//! `choose::chosen` delivers into `dst` and onto the resolving object as its
//! chosen type (CR 607.2). With `#CHOICE_TYPE_EXCEPT` the type whose id `dst` holds is not offered.

use gx_prog::op::{Arg, Instr};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, Regs, Routine};
use crate::control::choose::kind;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

impl Exec<'_> {
    /// Runs `CHOOSE_VALUE dst, choice, seat` (module docs).
    pub(super) fn choose_value_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        if matches!(b, Arg::Imm(i) if i >= super::option::OPTION_BASE) {
            return self.choose_option_step(g, d, routine, ins, pc);
        }
        if let Arg::Imm(i) = b
            && let Some(on) = super::counter_kind::register(i)
        {
            return self.choose_counter_kind(g, d, routine, ins, (on, pc));
        }
        if let Arg::Imm(i) = b
            && let Some(on) = super::counter_kind::next_of(i)
        {
            return self.next_counter_kind(g, routine, (a, Arg::Reg(on)), (pc, op));
        }
        if b == Arg::Imm(gx_prog::op::CHOICE_NUMBER) {
            return self.choose_number_step(g, d, routine, ins, pc);
        }
        let Arg::Reg(reg) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        // CR 608.2d, 205.3m: a creature type, delivered by the entry-choice
        // family into `reg` and onto the resolving object (`choose::chosen`).
        let (kind, [min, max]) = match b {
            Arg::Imm(gx_prog::op::CHOICE_TYPE) => (kind::TYPE, [0; 2]),
            Arg::Imm(gx_prog::op::CHOICE_TYPE_EXCEPT) => {
                let id = self
                    .val(routine, a, pc, op)?
                    .and_then(|v| u16::try_from(v).ok());
                let id = id.ok_or(ExecError::Operand { pc, op })?;
                (kind::TYPE, id.to_le_bytes())
            }
            Arg::Imm(i) => match gx_prog::op::choose::name_rule(i) {
                Some(rule) => (kind::NAME, [rule, 0]),
                None => return Err(ExecError::Operand { pc, op }),
            },
            _ => return Err(ExecError::Operand { pc, op }),
        };
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            self.set(a, 0);
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        // No answer yet is 0: zero names or a seat that left leaves `reg` 0.
        self.set(a, 0);
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind,
            seat,
            // One is picked: the two carry the rule a name must obey (CR 201.4a), or the type that
            // is not offered ([`name_resolve`]).
            min,
            max,
            reg,
        })
    }
}

/// The name choice in a resolution (`CHOOSE_VALUE`, CR 201.4, 101.3, 608.2d):
/// suspends the `Resolve` frame at `pc` with its registers and pushes a
/// `kind::NAME` `Choose` frame above it. With no name to choose the choice
/// is skipped without pushing a frame and `reg` stays 0.
pub(super) fn name_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    // The rule of a name, or the subtype id not offered, 0 for none (`choose_value_step`).
    let rule = u16::from_le_bytes([min, max]);
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    // CR 101.3: nothing to choose among poses nothing and `reg` stays 0.
    let none = if kind == crate::control::choose::kind::TYPE {
        !crate::control::choose::chosen::any_type_but(cx.env.derive.prog, rule)
    } else {
        !crate::control::choose::name::any(cx.env.derive.prog, min)
    };
    if none {
        return Ok(Flow::Continue);
    }
    let spec = crate::control::choose::Spec {
        kind,
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg,
    };
    let at = crate::control::choose::push(cx, &spec)?;
    if kind == crate::control::choose::kind::NAME {
        crate::control::choose::name::set_rule(cx, at, min)?;
    } else {
        crate::control::choose::chosen::set_except(cx, at, rule)?;
    }
    Ok(Flow::Continue)
}
