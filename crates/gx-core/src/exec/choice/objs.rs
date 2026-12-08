//! `gx-core::exec::choice::objs`: `CHOOSE_OBJS dst, filter, seat`, one choice
//! of any number of permanents and players (CR 701.34a, 608.2d).
//!
//! The op zeroes mask register `dst` and stops the run with
//! [`ExecError::Choose`] of kind `OBJECT | MIXED` at the op after it, `min`
//! 0 and `max` 255: the chooser picks any number of the battlefield
//! permanents that pass the op's filter and hold a counter, of any controller,
//! and of the live seats that hold a counter. [`resolve`] suspends the
//! `Resolve` frame and pushes the `Choose` frame (`choose/mixed.rs`); the
//! chosen permanents land in set register 0 and the chosen seats, as a mask
//! of `1 << seat`, in `dst`. A dead chooser register (CR 608.2b) empties both
//! and skips. Inside an open batch the op refuses (D4).
//!
//! The seat operand may carry a count word above the seat byte (gx-compile
//! `routine::chosen`): `n` in bits 8-15 asks for up to `n` battlefield
//! permanents that pass the filter, of any controller, with no counter test
//! and no seat candidates (CR 608.2d, 609.3: "untap up to four lands"). The
//! picks land in set register 0 as above; `dst` stays 0.
//!
//! Cost: one frame push and one decision per pick; nothing for a routine
//! without the op.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, Regs, Routine};
use crate::control::choose::{MIXED, Spec, kind, mixed};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

impl Exec<'_> {
    /// Runs `CHOOSE_OBJS` (module docs).
    pub(in crate::exec) fn choose_objs_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
    >(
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
        let [a, _, c] = ins.args;
        let Arg::Reg(reg) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        // No answer yet is "chose none".
        self.set(a, 0);
        let Some(s) = self.val(routine, c, pc, op)? else {
            return self.clear_set::<J, L, G>(g, d, log, mixed::SET_REG, pc);
        };
        let seat = Self::seat(g, s & 0xFF, pc, op)?;
        // A count word: up to `n` permanents, `mixed::PLAIN` (module docs).
        // A source of damage is exactly one pick (CR 609.7a).
        let (plain, min, max) = match (s >> 8) as u8 {
            0 => (0, 0, u8::MAX),
            mixed::SOURCE_WORD => (mixed::SOURCE, 1, 1),
            n => (mixed::PLAIN, 0, n),
        };
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OBJECT | MIXED | plain,
            seat,
            min,
            max,
            reg,
        })
    }
}

/// The `Resolve` frame's run stopped at a `CHOOSE_OBJS`: suspends the frame at
/// the op after it and pushes the mixed `Choose` frame above it, with its
/// candidates marked (`choose::mixed::begin`).
pub(super) fn resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    let Some((filter, source_obj, ctl, x)) =
        super::library::posed_filter(cx, f, last, Opcode::ChooseObjs)
    else {
        return Err(exec_error(e, last));
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    let plain = kind & mixed::PLAIN != 0;
    let source = kind & mixed::SOURCE != 0;
    let spec = Spec {
        kind: kind & !(mixed::PLAIN | mixed::SOURCE),
        seat,
        min,
        max,
        apnap: false,
        dest: f.at,
        reg,
    };
    let frame = crate::control::choose::push(cx, &spec)?;
    crate::control::resolve::put_set(cx, f.at, mixed::SET_REG, None)?;
    // CR 608.2d: a plain choice offers every permanent that passes the
    // filter, whoever controls it, and no seat.
    if source {
        mixed::begin_source(cx, frame, seat, &filter, (source_obj, x), ctl)?;
    } else if plain {
        crate::control::choose::object::begin(cx, frame, seat, &filter, (source_obj, x), ctl, 0)?;
    } else {
        mixed::begin(cx, frame, seat, &filter, (source_obj, x), ctl)?;
    }
    Ok(Flow::Continue)
}

/// The object family's choice in a resolution (`CHOOSE_OBJ`, CR 101.4,
/// 701.21): the `Resolve` frame suspends at the op after it, the set
/// register `reg` is emptied, and an `OBJECT` `Choose` frame above it asks
/// the seat (every live seat in APNAP order when the op named all seats) to
/// pick one permanent it controls among those that pass the op's filter
/// (`choose::object::begin`). The picks go into set register `reg`. A
/// `MIXED` choice (`CHOOSE_OBJS`) goes to [`resolve`].
pub(super) fn object_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    if matches!(e, ExecError::Choose { kind: k, .. } if k & MIXED != 0) {
        return resolve(cx, f, e, regs, kept, last);
    }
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
    let posed = super::library::posed_filter(cx, f, last, Opcode::ChooseObj)
        .or_else(|| super::library::posed_filter(cx, f, last, Opcode::ChooseHand));
    let Some((filter, source, ctl, x)) = posed else {
        return Err(exec_error(e, last));
    };
    // `CHOOSE_HAND` marks the chooser's own hand or graveyard instead of its
    // permanents (CR 608.2d, 400.3).
    let zone = kind & (kind::HAND_ZONE | kind::GRAVE_ZONE);
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    let spec = crate::control::choose::Spec {
        kind: kind & !crate::control::choose::APNAP,
        seat,
        min,
        max,
        apnap: kind & crate::control::choose::APNAP != 0,
        dest: f.at,
        reg,
    };
    let frame = crate::control::choose::push(cx, &spec)?;
    let among = zone == kind::SET_ZONE;
    // CR 608.2c: a choice among the cards a set register holds reads it
    // before the picks replace it.
    if !among {
        crate::control::resolve::put_set(cx, f.at, reg, None)?;
    }
    crate::control::choose::object::begin(cx, frame, seat, &filter, (source, x), ctl, zone)?;
    if among {
        crate::control::choose::object::within_set(cx, frame, f.at, reg)?;
        crate::control::resolve::put_set(cx, f.at, reg, None)?;
    }
    Ok(Flow::Continue)
}
