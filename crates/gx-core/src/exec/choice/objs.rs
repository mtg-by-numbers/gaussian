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
//! Operand `c` packs `(seat, min, max, mode[, hand_owner])` via
//! [`gx_prog::op::choose_objs`] (CR 608.2d, 609.3).
//!
//! Cost: one frame push and one decision per pick; nothing for a routine
//! without the op.

use gx_prog::filter as pf;
use gx_prog::op::{Arg, Instr, Opcode, choose_hand, choose_objs};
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
        let (seat_raw, min, max, mode, hand_owner) = choose_objs::unpack(s);
        let seat = Self::seat(g, u32::from(seat_raw), pc, op)?;
        if max == 0 {
            return self.clear_set::<J, L, G>(g, d, log, mixed::SET_REG, pc);
        }
        let min = min.min(max);
        let flag = mixed_flag(mode).ok_or(ExecError::Operand { pc, op })?;
        if mixed_owner_mode(mode) {
            let owner = Self::seat(g, u32::from(hand_owner), pc, op)?;
            // `owner` rides in `a` into `resolve` and is cleared on delivery.
            self.set(a, u32::from(owner));
        }
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OBJECT | MIXED | flag,
            seat,
            min,
            max,
            reg,
        })
    }

    /// Runs `CHOOSE_SEAT dst, cands, who` (CR 608.2d, 102.3, 800.4a, 101.4):
    /// `who` packs chooser seat in bits 0-7, `min` in bits 8-15, `max` in
    /// bits 16-23 (255 = any number; APNAP all-seats is refused with
    /// [`ExecError::Operand`]). A dead `who` or `cands` register (CR 608.2b),
    /// no live candidate, or `max == 0` leaves `dst = 0` and continues
    /// without suspending; otherwise `dst` carries the live candidate mask
    /// into suspension and delivery overwrites it with the picked seat mask.
    pub(in crate::exec) fn choose_seat_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let Arg::Reg(reg) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        self.set(a, 0);
        let Some(who) = self.val(routine, c, pc, op)? else {
            return Ok(());
        };
        // APNAP (`ALL_SEATS`) is not built: `Self::seat` rejects any seat
        // index past the game's seat count with `ExecError::Operand`.
        let seat = Self::seat(g, who & 0xFF, pc, op)?;
        let min = ((who >> 8) & 0xFF) as u8;
        let max = ((who >> 16) & 0xFF) as u8;
        let Some(cands) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        let m = (cands as u8) & Self::playing(g);
        if m == 0 || max == 0 {
            return Ok(());
        }
        self.set(a, u32::from(m));
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OBJECT | MIXED,
            seat,
            min,
            max,
            reg,
        })
    }

    /// The mask of the seats still in the game (CR 800.4a).
    pub(super) fn playing<G: EmitStore + Source>(g: &mut G) -> u8 {
        let n = super::super::seats(g);
        let all = ((1u16 << n) - 1) as u8;
        let left = g
            .regions()
            .header
            .seat_fields
            .get(core::mem::offset_of!(
                gx_state::store::d13_multiplayer::SeatHeader,
                left
            ))
            .copied()
            .unwrap_or(0);
        all & !left
    }
}

/// The `mixed::*` flag bits of a `CHOOSE_OBJS` `mode`, or `None` for an unknown one.
pub(crate) fn mixed_flag(mode: u8) -> Option<u8> {
    Some(match mode {
        choose_objs::PLAIN => mixed::PLAIN,
        choose_objs::COUNTERS => 0,
        choose_objs::SOURCE => mixed::SOURCE,
        choose_objs::PAY_UNLESS => mixed::PAY_UNLESS,
        choose_objs::PAY_MAY => mixed::PAY_MAY,
        choose_objs::HAND => mixed::HAND,
        choose_objs::HAND_GRAVE => mixed::HAND_GRAVE,
        choose_objs::RECIPIENT => mixed::RECIPIENT,
        _ => return None,
    })
}

/// Whether a `CHOOSE_OBJS` `mode` names an object owner seat.
pub(crate) fn mixed_owner_mode(mode: u8) -> bool {
    matches!(
        mode,
        choose_objs::HAND | choose_objs::HAND_GRAVE | choose_objs::RECIPIENT
    )
}

/// The bounds `(min, max)` of a `CHOOSE_OBJS` operand word.
pub(crate) fn mixed_bounds(raw: u32) -> (u8, u8) {
    let (_, min, max, _, _) = choose_objs::unpack(raw);
    (min.min(max), max)
}

/// The bounds `(min, max)` and mode of a `CHOOSE_HAND` operand word.
pub(crate) fn hand_bounds(raw: u32) -> (u8, u8, u8) {
    let (_, min, max, mode) = choose_hand::unpack(raw);
    (min.min(max), max, mode)
}

/// The bounds `(min, max)` of a `CHOOSE_OBJ` operand word: its seat word's high byte holds the
/// pick count, bit 7 "up to" (CR 608.2d, 609.3).
pub(crate) fn obj_bounds(raw: u32) -> (u8, u8) {
    let word = (raw >> 8) as u8;
    let upto = word & 0x80 != 0;
    let n = (word & 0x7F).max(1);
    (if upto { 0 } else { n }, n)
}

/// Decodes the temporary `mixed::*` bits of a `CHOOSE_OBJS` `ExecError::Choose`
/// `kind` into `(plain, source, hand, yard, recipient, pay_flag)`.
fn mixed_flags(kind: u8) -> (bool, bool, bool, bool, bool, Option<u8>) {
    match kind & (mixed::PLAIN | mixed::SOURCE | mixed::HAND) {
        mixed::RECIPIENT => (false, false, false, false, true, None),
        mixed::PAY_UNLESS => (
            true,
            false,
            false,
            false,
            false,
            Some(mixed::PAY_UNLESS_FLAG),
        ),
        mixed::PAY_MAY => (true, false, false, false, false, Some(mixed::PAY_MAY_FLAG)),
        f => {
            let (p, s, h) = (
                f & mixed::PLAIN != 0,
                f & mixed::SOURCE != 0,
                f & mixed::HAND != 0,
            );
            (p, s, h, h && p, false, None)
        }
    }
}

/// One choice to pose or pose again: its kind, seat, list filter, source, controller, and the
/// destination register and bounds it reads or writes (CR 608.2d, 609.3).
pub(crate) struct Pose<'a> {
    pub kind: u8,
    pub seat: u8,
    pub reg: u8,
    pub bounds: (u8, u8),
    pub filter: &'a pf::Filter,
    pub src: (u32, i16),
    pub ctl: u8,
    pub owner: Option<u8>,
    pub again: bool,
}

/// Whether a rebuilt list takes out what can't be done ([`forbidden::leave_out`]); engine point
/// `returned-card-not-pruned` (CR 614.17b, 608.2d) is wrong.
fn prune_again(again: bool) -> bool {
    if !again {
        return true;
    }
    !gx_state::mutant::on("returned-card-not-pruned")
}

/// Sets `FrameChoose.{min,max}` to the bounds the choice asks for before [`clamp_bounds`]
/// clamps them to its candidates: the same at first pose and when the list is built again.
fn set_bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    frame: u16,
    (min, max): (u8, u8),
) -> Result<(), StepError> {
    crate::control::choose::set_bounds(cx, frame, min, max)
}

/// Poses a mixed choice on the frame `frame` above `Resolve` frame `f`: marks its candidates,
/// takes out what can't be done, and clamps its bounds. One path for the first pose and for the
/// list built again after a departure (CR 608.2d, 610.3, 800.4a).
pub(crate) fn pose_mixed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    (last, pc): (u16, u16),
    regs: &Regs,
    pose: &Pose<'_>,
) -> Result<(), StepError> {
    let Pose {
        kind,
        seat,
        bounds,
        filter,
        src,
        ctl,
        owner,
        again,
        ..
    } = pose;
    let (plain, source, hand, yard, recipient, pay_flag) = mixed_flags(*kind);
    set_bounds(cx, frame, *bounds)?;
    crate::control::resolve::put_set(cx, f.at, mixed::SET_REG, None)?;
    // CR 608.2d: a plain choice offers every permanent that passes the
    // filter, whoever controls it, and no seat.
    if recipient {
        mixed::begin_recipient(cx, frame, owner.unwrap_or(0), filter, *src)?;
    } else if hand {
        mixed::begin_hand(cx, frame, owner.unwrap_or(0), filter, *src, *ctl, yard)?;
    } else if source {
        mixed::begin_source(cx, frame, *seat, filter, *src, *ctl)?;
    } else if plain {
        crate::control::choose::object::begin(cx, frame, *seat, filter, *src, *ctl, 0)?;
        if let Some(flag) = pay_flag {
            mixed::set_pay_flag(cx, frame, flag)?;
        }
    } else {
        mixed::begin(cx, frame, *seat, filter, *src, *ctl)?;
    }
    if prune_again(*again) {
        super::forbidden::leave_out(cx, f, frame, (last, pc), mixed::SET_REG, regs)?;
    }
    crate::control::choose::clamp_bounds(cx, frame)?;
    Ok(())
}

/// Poses an `OBJECT` choice on the frame `frame` above `Resolve` frame `f`: marks its candidates,
/// takes out what can't be done, and clamps its bounds. One path for the first pose and for the
/// list built again after a departure (CR 608.2d, 610.3, 800.4a).
pub(crate) fn pose_object<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    (last, pc): (u16, u16),
    regs: &Regs,
    pose: &Pose<'_>,
) -> Result<(), StepError> {
    let Pose {
        kind,
        seat,
        reg,
        bounds,
        filter,
        src,
        ctl,
        again,
        ..
    } = pose;
    let zone = kind & (kind::HAND_ZONE | kind::GRAVE_ZONE);
    set_bounds(cx, frame, *bounds)?;
    super::tell_earlier(cx, (f, last), frame, regs)?;
    let among = zone == kind::SET_ZONE;
    // CR 608.2c: a choice among the cards a set register holds reads it
    // before the picks replace it.
    if !among {
        crate::control::resolve::put_set(cx, f.at, *reg, None)?;
    }
    crate::control::choose::object::begin(cx, frame, *seat, filter, *src, *ctl, zone)?;
    if among {
        crate::control::choose::object::within_set(cx, frame, f.at, *reg)?;
        crate::control::resolve::put_set(cx, f.at, *reg, None)?;
    }
    if prune_again(*again) {
        super::forbidden::leave_out(cx, f, frame, (last, pc), *reg, regs)?;
    }
    crate::control::choose::clamp_bounds(cx, frame)?;
    Ok(())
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
    if let Some((filter, source_obj, ctl, x)) =
        super::library::posed_filter(cx, f, last, Opcode::ChooseObjs)
    {
        crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
        let (_, _, hand, _, recipient, _) = mixed_flags(kind);
        let spec = Spec {
            kind: kind & !(mixed::PLAIN | mixed::SOURCE | mixed::HAND),
            seat,
            min,
            max,
            apnap: false,
            dest: f.at,
            reg,
        };
        let frame = crate::control::choose::push(cx, &spec)?;
        let owner =
            (hand || recipient).then_some(regs.r.get(usize::from(reg)).copied().unwrap_or(0) as u8);
        let pose = Pose {
            kind,
            seat,
            reg,
            bounds: (min, max),
            filter: &filter,
            src: (source_obj, x),
            ctl,
            owner,
            again: false,
        };
        pose_mixed(cx, f, frame, (last, pc), regs, &pose)?;
        return Ok(Flow::Continue);
    }
    if super::library::posed_instr(cx, f, last).is_some_and(|i| i.op == Opcode::ChooseSeat) {
        crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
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
        let cands = regs.r.get(usize::from(reg)).copied().unwrap_or(0) as u8;
        mixed::begin_seats(cx, frame, cands)?;
        crate::control::choose::clamp_bounds(cx, frame)?;
        return Ok(Flow::Continue);
    }
    Err(exec_error(e, last))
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
    // Engine point (CR 702.47b): wrong, a spliced text's choice is passed over.
    if gx_state::mutant::on("spliced-choice-skipped") && crate::control::resolve::in_splice(cx, f) {
        crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
        return Ok(Flow::Continue);
    }
    let posed = super::library::posed_filter(cx, f, last, Opcode::ChooseObj)
        .or_else(|| super::library::posed_filter(cx, f, last, Opcode::ChooseHand));
    let Some((filter, source, ctl, x)) = posed else {
        return Err(exec_error(e, last));
    };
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
    let pose = Pose {
        kind,
        seat,
        reg,
        bounds: (min, max),
        filter: &filter,
        src: (source, x),
        ctl,
        owner: None,
        again: false,
    };
    pose_object(cx, f, frame, (last, pc), regs, &pose)?;
    Ok(Flow::Continue)
}
