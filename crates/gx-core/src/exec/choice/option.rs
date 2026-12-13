//! `gx-core::exec::choice::option`: `CHOOSE_VALUE` for one of `n` options
//! (CR 608.2d, 700.2).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat`, for `2 <= n <= OPTION_MAX`,
//! zeroes `dst` and stops the run with [`ExecError::Choose`] of kind
//! [`kind::OPTION`] at the op after it, carrying `n` in `max`. Inside an open
//! batch it refuses with [`ExecError::BatchNested`] (D4). A dead seat register
//! skips cleanly with `dst = 0` (CR 608.2b), and so does a seat that has left
//! the game when the immediate carries [`OPTION_LIVE`] (no CR 800.4g pass-on: the caller says no answer matters).
//!
//! [`option_resolve`] suspends the `Resolve` frame at `pc` and pushes a
//! `kind::OPTION` `Choose` frame above it, with `n` kept in the frame; the
//! chosen index is delivered into `dst`.

use gx_prog::op::{Arg, Instr};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, Regs, Routine};
use crate::control::choose::kind;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

pub use gx_prog::op::{OPTION_BASE, OPTION_LIVE, OPTION_MAX};

impl Exec<'_> {
    /// Whether `seat` has left the game (the header's left mask, CR 800.4a).
    #[cold]
    #[inline(never)]
    fn left<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> bool {
        let at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
        let mask = g.regions().header.seat_fields.get(at).copied().unwrap_or(0);
        mask >> seat & 1 != 0
    }

    /// Runs `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat` (module docs).
    pub(super) fn choose_option_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let (Arg::Reg(reg), Arg::Imm(i)) = (a, b) else {
            return Err(ExecError::Operand { pc, op });
        };
        let live_only = i & OPTION_LIVE != 0;
        let n = (i & !OPTION_LIVE).wrapping_sub(OPTION_BASE);
        if !(2..=OPTION_MAX).contains(&n) {
            return Err(ExecError::Operand { pc, op });
        }
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            self.set(a, 0);
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        self.set(a, 0);
        if live_only && Self::left(g, seat) {
            return Ok(());
        }
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::OPTION,
            seat,
            min: 1,
            max: n as u8,
            reg,
        })
    }
}

/// The option choice in a resolution: suspends the `Resolve` frame at `pc`
/// and pushes a `kind::OPTION` `Choose` frame above it (`max` of the error is
/// the option count, kept in the frame's `filter`).
pub(super) fn option_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
        max,
        reg,
        ..
    } = e
    else {
        return Err(exec_error(e, last));
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    pose(cx, f, (kind, seat, max, reg))
}

/// The option choice in a mana ability (CR 605.3b, 106.1b: each mana "in any
/// combination of colors" is a choice of its own): the `Activate` frame stops
/// at `pc` and goes on with the answer ([`crate::control::activate::answered`]).
pub(super) fn option_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        max,
        reg,
        ..
    } = e
    else {
        return Err(exec_error(e, last));
    };
    crate::control::activate::asks(cx, f, (pc, reg))?;
    pose(cx, f, (kind, seat, max, reg))
}

/// Pushes the `OPTION` frame of `max` options above frame `f`.
fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (kind, seat, max, reg): (u8, u8, u8, u8),
) -> Result<Flow, StepError> {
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
    crate::control::choose::option::set_count(cx, at, max)?;
    Ok(Flow::Continue)
}
