//! `gx-core::exec::choice::option`: `CHOOSE_VALUE` for one, or a subset
//! (`min..=max`), of `n` numbered options (CR 608.2d, 700.2).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! - Single-pick: `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat`, for
//!   `2 <= n <= OPTION_MAX`, delivers the chosen index `0..n` into `dst`.
//!   The chooser operand is `seat | barred << OPTION_BARRED`: an option of `barred` can't be
//!   done, so it can't be chosen (CR 608.2d) and is not listed. With one option left it is the
//!   answer and nothing is asked; with none the answer is 0. With [`OPTION_DRAWS`] in the immediate
//!   the options are numbers of cards to draw, and those the seat may not draw are barred too.
//! - Multi-pick: `CHOOSE_VALUE dst, #choose_option::pack(n, min, max), seat`
//!   (`2 <= n <= OPTION_BARS`, `0 <= min <= max <= n`, `max >= 1`) pushes a
//!   multi-pick `kind::OPTION` frame (chosen options leave the list, `DONE`
//!   once `picked >= min`) and delivers the `1 << i` bitmask into `dst`.
//!
//! - A number: `CHOOSE_VALUE dst, #CHOICE_NUMBER, seat` with the lowest and the highest number in
//!   `dst` (`gx_prog::op::number_range`) is the single pick whose option `i` is the number `i`.
//!
//! All refuse inside an open batch with [`ExecError::BatchNested`] (D4). A
//! dead seat register skips cleanly with `dst = 0` (CR 608.2b), and so does a
//! seat that has left the game when the immediate carries [`OPTION_LIVE`] (no
//! CR 800.4g pass-on).

use gx_prog::op::{Arg, Instr, choose_option};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Source};

use super::super::sticker::{self, STICKER_ERR};
use super::super::{Exec, ExecError, Regs, Routine};
use crate::control::choose::kind;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

pub use gx_prog::op::{
    OPTION_BARRED, OPTION_BASE, OPTION_DRAWS, OPTION_LIVE, OPTION_MAX, OPTION_VOTES,
};

/// Bit 4 of `ExecError::Choose.kind`: marks a multi-pick `OPTION` suspension
/// (`min` packs `lo | (n << 4)`, `max` holds `hi`); stripped before pushing the
/// frame.
const MULTI_ERR: u8 = 0x10;

impl Exec<'_> {
    /// Runs `CHOOSE_VALUE dst, #choice, seat` for single- or multi-pick options.
    pub(super) fn choose_option_step<G: EmitStore + Source>(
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
        let (Arg::Reg(reg), Arg::Imm(i)) = (a, b) else {
            return Err(ExecError::Operand { pc, op });
        };
        // Read for one pick alone: in a multi-pick the bit is part of `max`.
        let draws = i & (choose_option::MULTI | OPTION_DRAWS) == OPTION_DRAWS;
        let (n, lo, hi, live_only, multi) = if i & choose_option::MULTI != 0 {
            let Some((n, lo, hi, live_only)) = choose_option::unpack(i) else {
                return Err(ExecError::Operand { pc, op });
            };
            (n, lo, hi, live_only, true)
        } else {
            let live_only = i & OPTION_LIVE != 0;
            let n = (i & ((1 << OPTION_VOTES) - 1) & !(OPTION_LIVE | OPTION_DRAWS))
                .wrapping_sub(OPTION_BASE);
            if !(2..=OPTION_MAX).contains(&n) {
                return Err(ExecError::Operand { pc, op });
            }
            (n as u8, 1, 1, live_only, false)
        };
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            self.set(a, 0);
            return Ok(());
        };
        // Bits above the options are no option: the seat's own test refuses them.
        let barred = if multi {
            0
        } else {
            s >> OPTION_BARRED & ((1 << n) - 1)
        };
        let seat = Self::seat(g, s & !(barred << OPTION_BARRED), pc, op)?;
        self.set(a, 0);
        if live_only && super::super::each::left(g, seat) {
            return Ok(());
        }
        let prog = self.work.derive.prog;
        let barred = if multi || (!prog.has_cant_move() && !prog.has_cant_enter()) {
            barred
        } else {
            barred | self.barred_options(g, d, routine, (pc, n))
        };
        let barred = if draws {
            barred | self.barred_draws(g, d, (seat, n))
        } else {
            barred
        };
        if let Some(only) = only_option(n, barred) {
            self.set(a, only);
            return Ok(());
        }
        if multi {
            Err(ExecError::Choose {
                pc: pc.wrapping_add(1),
                kind: kind::OPTION | MULTI_ERR,
                seat,
                min: lo | (n << 4),
                max: hi,
                reg,
            })
        } else {
            // One past the first eight that can't be done has no bit in the frame: a counted stall, never offered.
            let barred = u8::try_from(barred).map_err(|_| ExecError::Number(pc))?;
            Err(one(pc.wrapping_add(1), seat, (n, barred), reg))
        }
    }
}

impl Exec<'_> {
    /// Runs `CHOOSE_VALUE dst, #CHOICE_NUMBER, seat`: the numbered options from the lowest number to
    /// the highest that `dst` holds, those below the lowest left out (CR 107.1, 608.2d). A number of counters
    /// to move is 0 unasked where none can move (CR 122.5).
    pub(super) fn choose_number_step<G: EmitStore + Source>(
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
        let [a, _, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        // A number worked out from an object that is gone is none.
        let word = self.val(routine, a, pc, op)?.unwrap_or(0);
        let Arg::Reg(reg) = a else {
            return Err(bad);
        };
        // The highest number is past what the routine keeps for one object.
        let word = u16::try_from(word).map_err(|_| ExecError::Number(pc))?;
        let [lo, hi] = word.to_le_bytes();
        if word != 0 && gx_prog::op::number_range(lo, hi).is_none() {
            return Err(bad);
        }
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        self.set(a, 0);
        if word == 0 || !self.moves_the_number(g, d, routine, (pc.wrapping_add(1), reg)) {
            return Ok(());
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        let below = ((1u16 << lo) - 1) as u8;
        Err(one(pc.wrapping_add(1), seat, (hi + 1, below), reg))
    }
}

/// The question of one pick among `n` options, without those of `barred`, going on at `pc`: the
/// one place that raises it, since its `min` is a mask, not a count.
pub(in crate::exec) const fn one(pc: u16, seat: u8, (n, barred): (u8, u8), reg: u8) -> ExecError {
    ExecError::Choose {
        pc,
        kind: kind::OPTION,
        seat,
        min: barred,
        max: n,
        reg,
    }
}

/// The answer of a choice among `n` options that leaves nothing to choose: the one option not in
/// `barred`, or 0 when each is (CR 608.2d); `None` when two or more can be chosen.
fn only_option(n: u8, barred: u32) -> Option<u32> {
    let open = !barred & ((1 << n) - 1);
    match open.count_ones() {
        0 => Some(0),
        1 => Some(open.trailing_zeros()),
        _ => None,
    }
}

/// The option choice in a resolution: suspends the `Resolve` frame at `pc`
/// and pushes a `kind::OPTION` `Choose` frame above it (single-pick keeps `n`
/// in `filter`, and `min` is the options that can't be done; multi-pick also sets the multi flag
/// and frame `min`/`max`).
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
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    if kind & super::counter_kind::KIND_ERR != 0 {
        return super::counter_kind::pose(cx, f, (seat, max, reg), min);
    }
    if kind & MULTI_ERR != 0 {
        pose_multi(cx, f, (seat, min & 0x0f, max, min >> 4, reg))
    } else {
        // CR 123.3: the stickers that can't be put are found again, one bit each past what an error holds.
        let (kind, max, barred) = if kind & STICKER_ERR != 0 {
            let open = sticker::open(cx.g, cx.env.derive.prog, seat, max);
            (kind & !STICKER_ERR, sticker::OPTIONS, !open)
        } else {
            (kind, max, min.into())
        };
        let at = pose(cx, f, (kind, seat, max, reg), barred)?;
        super::tell_earlier(cx, (f, last), at, regs)?;
        Ok(Flow::Continue)
    }
}

/// The option choice in a mana ability (CR 605.3b, 106.1b: each mana "in any
/// combination of colors" is a choice of its own): single-pick only.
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
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    if kind & (MULTI_ERR | super::counter_kind::KIND_ERR | STICKER_ERR) != 0 {
        return Err(exec_error(e, last));
    }
    crate::control::activate::asks(cx, f, (pc, reg))?;
    pose(cx, f, (kind, seat, max, reg), min.into())?;
    Ok(Flow::Continue)
}

/// Pushes a single-pick `OPTION` frame of `max` options, without those of `barred`, above frame
/// `f`, and answers where it is.
fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (kind, seat, max, reg): (u8, u8, u8, u8),
    barred: u32,
) -> Result<u16, StepError> {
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
    if barred != 0 {
        crate::control::choose::option::bar(cx, at, barred)?;
    }
    Ok(at)
}

/// Pushes a multi-pick `OPTION` frame of `n` options (`min..=max`) above `f`.
fn pose_multi<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, min, max, n, reg): (u8, u8, u8, u8, u8),
) -> Result<Flow, StepError> {
    let spec = crate::control::choose::Spec {
        kind: kind::OPTION,
        seat,
        min,
        max,
        apnap: false,
        dest: f.at,
        reg,
    };
    let at = crate::control::choose::push(cx, &spec)?;
    crate::control::choose::option::set_multi(cx, at, n)?;
    Ok(Flow::Continue)
}
