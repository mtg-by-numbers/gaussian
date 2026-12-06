//! `gx-core::exec` run state: the register file, context, routine and working memory.
//!
//! Design: [02-ir-program-filters.md, "Evaluation model"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue).
//! [`Regs`], [`Context`], [`Routine`], [`Work`] and [`Done`] are the plain data an
//! [`Exec`](super::Exec) run reads and writes; `exec` re-exports them.

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, REGS};
use gx_state::event::Event;
use gx_view::derive::PullCx;

/// The register file: the `Resolve` frame's eight u32 registers (04,
/// 04-frame-resolve) and their dead bits (CR 608.2b: an op that reads a dead
/// register skips). It lives in this struct until frames hold it; then the
/// frame bytes are the register file and writes go through `FrameSet`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Regs {
    /// Register values.
    pub r: [u32; REGS as usize],
    /// Bit `i` set: register `i` is dead.
    pub dead: u8,
}

impl Regs {
    /// Every register zero and live.
    pub const ZERO: Self = Self {
        r: [0; REGS as usize],
        dead: 0,
    };
}

/// The eight context slots of a routine (02, "Op catalogue": `ctx.self` to `ctx.x`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Context {
    /// Slot values by [`Ctx`] number.
    pub slots: [u32; 8],
}

impl Context {
    /// A context with `controller` and `active` set and every other slot zero.
    pub const fn seats(controller: u8, active: u8) -> Self {
        const _: () = assert!(
            Ctx::Controller as usize == 1 && Ctx::Owner as usize == 2 && Ctx::Active as usize == 3
        );
        Self {
            slots: [
                0,
                controller as u32,
                controller as u32,
                active as u32,
                0,
                0,
                0,
                0,
            ],
        }
    }
}

/// A routine: its ops and its constant pool (02-routine: `op_first`, `const_first`).
#[derive(Clone, Copy, Debug)]
pub struct Routine<'a> {
    /// The ops, pc 0 first.
    pub ops: &'a [Op],
    /// The constant pool a `k` operand indexes.
    pub consts: &'a [u32],
}

/// Caller-owned working memory for one run (D2): `Scratch.staged`,
/// `Scratch.staging`, and the program and `Scratch` walk regions `act`
/// pulls `repl_index` with (F6). Nothing in it outlives the run.
pub struct Work<'a> {
    /// Staged event rows of the open batch.
    pub staged: &'a mut [Event],
    /// Payload words: shuffle orders, at the offset a `Shuffle` row's `c` names.
    pub payload: &'a mut [u16],
    /// The program and walk regions for derive pulls.
    pub derive: PullCx<'a>,
}

impl<'w> Work<'w> {
    /// The working memory of an [`Env`](crate::control::Env): its staged
    /// rows, payload staging and derive walk (exec works in
    /// the caller's `Scratch`, the same regions every control frame uses).
    pub fn from_env<C>(env: &'w mut crate::control::Env<'_, C>) -> Self {
        Self {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: PullCx {
                prog: env.derive.prog,
                work: gx_view::derive::Work::work(&mut env.derive.work),
            },
        }
    }
}

/// How a run ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Done {
    /// The routine's result: 0 from `RET`, the operand of `RETURN`.
    pub result: u32,
    /// Ops executed.
    pub steps: u32,
    /// Event batches emitted.
    pub batches: u32,
}
