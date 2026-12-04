//! `gx-core::control::activate::potential::branch::cond`: the predicate proof
//! that picks one arm of a conditional mana ability (CR 605.3a, 601.2g,
//! 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `gx-compile` lowers `if (cond) { ... } else { ... }` as the ops that
//! compute `cond` (`COUNT`, a compare, `MIN`, `MAX`) immediately followed by
//! `JUMP_IF_NOT r, #else` on the register they leave 1 or 0 in
//! (`gx-compile::routine::flow`). [`taken_arm`] walks back from that jump over
//! the ops that compute the tested register and evaluates them when every one
//! of them is a reader of the board the scan already has: `COUNT` of a filter
//! over the layer walk's `chars` entries, and register arithmetic. The caller
//! then sums the arm the board takes instead of the per-key minimum of both.
//!
//! The walk is sound because the caller has already proved the ability is one
//! forward `if / else` with no other control flow: `branch::sum_linear`
//! refuses a prefix, an arm or a tail that holds a jump or a loop, so no op
//! outside the jump at `jump_pc` can enter the range the walk reads, and the
//! nearest preceding write of a register is the one that reaches the jump.
//!
//! Anything else refuses and the caller keeps its minimum: a predicate over a
//! register the routine loads from the context (`ctx.x`, a target, a kicker
//! count), a `TEST` of a filter on one object, a filter whose atoms read the
//! ability rather than the candidate (its source, its host, its chosen type or
//! colour), and a `COUNT` whose filter would need a resolving frame's context
//! (an event group). Never a `then` arm without a proof.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, Slot};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::is_flow_op;
use crate::control::activate::{Ctx, GameStore};

/// The most ops the walk reads back from the jump for one register.
const WALK: u8 = 8;

/// The most operands one predicate nests (`LE r0, #1, r0` over `COUNT r0` is
/// two; `All(..)` adds a `MIN` per part).
const DEPTH: u8 = 6;

/// Whether the `then` arm of the `if / else` at `jump_pc` runs: `Some(true)`
/// for the `then` arm, `Some(false)` for the `else` arm, `None` when the
/// predicate cannot be proved (CR 605.3a: the caller then keeps its per-key
/// minimum of both arms).
#[cold]
#[inline(never)]
pub(super) fn taken_arm<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    seat: u8,
    jump_pc: usize,
) -> Option<bool> {
    let ins = Instr::decode(*ops.get(jump_pc)?).ok()?;
    // The `if / else` lowering (`gx-compile::routine::flow`) jumps to the
    // `else` arm when the predicate's register is 0: nonzero runs `then`.
    if ins.op != Opcode::JumpIfNot {
        return None;
    }
    let Arg::Reg(r) = *ins.args.first()? else {
        return None;
    };
    Some(reg_value(cx, ops, consts, seat, r, jump_pc, DEPTH)? != 0)
}

/// The value register `r` holds when the op at `at` reads it: the nearest
/// preceding op that writes it, and no control flow in between (see the
/// module doc for why the range is straight-line).
fn reg_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    seat: u8,
    r: u8,
    at: usize,
    depth: u8,
) -> Option<u32> {
    if depth == 0 {
        return None;
    }
    let mut pc = at;
    for _ in 0..WALK {
        pc = pc.checked_sub(1)?;
        let op = *ops.get(pc)?;
        if is_flow_op(op.opcode)
            || op.opcode == Opcode::Ret as u8
            || op.opcode == Opcode::Return as u8
        {
            return None;
        }
        let ins = Instr::decode(op).ok()?;
        if ins.op.info().has(Slot::Dst) && ins.args.first() == Some(&Arg::Reg(r)) {
            return op_value(cx, ops, consts, seat, ins, pc, depth - 1);
        }
    }
    None
}

/// The value of `a` read at the op `at`, with the arithmetic exactly as
/// `gx-core::exec::arith` runs it.
fn arg_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    seat: u8,
    a: Arg,
    at: usize,
    depth: u8,
) -> Option<u32> {
    match a {
        Arg::Imm(v) => Some(u32::from(v)),
        Arg::Const(k) => consts.get(usize::from(k)).copied(),
        Arg::Reg(r) => reg_value(cx, ops, consts, seat, r, at, depth),
        Arg::None | Arg::Ctx(_) => None,
    }
}

/// The value the op `ins` at `at` leaves in its register.
fn op_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    seat: u8,
    ins: Instr,
    at: usize,
    depth: u8,
) -> Option<u32> {
    match ins.op {
        Opcode::Load => arg_value(cx, ops, consts, seat, ins.args[1], at, depth),
        Opcode::Count => {
            let Arg::Imm(k) = ins.args[1] else {
                return None;
            };
            count_matches(cx, consts, seat, usize::from(k))
        }
        Opcode::Add
        | Opcode::Sub
        | Opcode::Min
        | Opcode::Max
        | Opcode::Eq
        | Opcode::Ne
        | Opcode::Lt
        | Opcode::Le => {
            let x = arg_value(cx, ops, consts, seat, ins.args[1], at, depth)?;
            let y = arg_value(cx, ops, consts, seat, ins.args[2], at, depth)?;
            Some(arith(ins.op, x, y))
        }
        _ => None,
    }
}

/// `op` over `x` and `y`, as `crate::exec::arith` computes it: wrapping for
/// `ADD` and `SUB`, signed for `MIN`, `MAX`, `LT` and `LE` (CR 107.1).
fn arith(op: Opcode, x: u32, y: u32) -> u32 {
    let (sx, sy) = (x as i32, y as i32);
    match op {
        Opcode::Add => x.wrapping_add(y),
        Opcode::Sub => x.wrapping_sub(y),
        Opcode::Min => sx.min(sy) as u32,
        Opcode::Max => sx.max(sy) as u32,
        Opcode::Eq => u32::from(x == y),
        Opcode::Ne => u32::from(x != y),
        Opcode::Lt => u32::from(sx < sy),
        _ => u32::from(sx <= sy),
    }
}

/// How many objects the filter at `consts[k..]` matches for `seat`, as the
/// `COUNT` op counts them (CR 608.2b; `crate::exec::each` reads the same live
/// `chars` entries in slot order).
fn count_matches<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    consts: &[u32],
    seat: u8,
    k: usize,
) -> Option<u32> {
    let f = pf::Filter::decode(consts.get(k..)?)?;
    if reads_context(&f) {
        return None;
    }
    // A stalled pull (D5) only costs the proof: the caller keeps its minimum,
    // and the scan has already read `chars` for every source it admits.
    cx.pull(ViewId::Chars).ok()?;
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    // CR 109.5: `COUNT` counts for the ability's controller, the seat the
    // scan is building the supply for.
    let cx_f = FilterCx {
        controller: seat,
        ..FilterCx::default()
    };
    let r = cx.g.regions();
    let free = zone::NONE;
    let mut n = 0u32;
    for (si, s) in r.slots.iter().enumerate() {
        if s.zone == free || s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, si) else {
            continue;
        };
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        if pf::test(&f, &chars::candidate(prog, &e, o, &f, Some(s)), &cx_f) {
            n = n.saturating_add(1);
        }
    }
    Some(n)
}

/// Whether `f` reads what only a resolving frame holds: an event group, or an
/// atom about the ability rather than the candidate (its source, the object it
/// is attached to, the object its source became, the type or colour it chose).
/// None of these can be answered from `chars` and the seat alone.
fn reads_context(f: &pf::Filter) -> bool {
    f.is_event_group()
        || f.reads_attached()
        || f.reads_source_card()
        || f.reads_chosen()
        || f.atoms
            .iter()
            .take(usize::from(f.atoms_n))
            .any(|a| a.kind == pf::atom::SOURCE)
}
