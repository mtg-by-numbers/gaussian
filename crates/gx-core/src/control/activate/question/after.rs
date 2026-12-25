//! `gx-core::control::activate::question::after`: what a mana ability does besides its mana that no
//! payment under way can feel (CR 601.2g, 603.3, 603.12, 605.3b).
//!
//! A mana ability resolves at once, so what its effect does itself counts for the payment. A trigger
//! it sets up does not: a delayed or a reflexive one is put on the stack the next time a player
//! would get priority, which nobody does while a cost is paid. One that adds mana could be a mana
//! ability and resolve at once (CR 605.1b, 605.4a), so an ability that sets up such a one is not
//! read, nor one whose effect has any other part: a choice to give something up, a counter.
//!
//! Life that it gives is another matter ([`heals`]): it takes nothing from the mana, so a yes stands
//! without it, and where the player of the ability could gain it, a no is not sure (CR 119.3, 119.4).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::delayed;
use gx_prog::filter::seats;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_view::ce::part::Op as Part;
use gx_view::derive::Program;

use crate::control::combat::require::{OBJ_SKIP_UNTAP, OBJ_SKIP_YOUR_UNTAP};

/// Whether `ab` adds its mana first and always, and all that follows is felt only after the payment.
pub(super) fn only(prog: &dyn Program, ab: &Ability<'_>) -> bool {
    // Engine point (wrong): with any other part an ability's mana is not known.
    if gx_state::mutant::on("judge-later-trigger-hides-the-mana") {
        return false;
    }
    let (mut jumped, life) = (false, heals(ab).is_some());
    ab.effect.ops.iter().all(|&op| {
        jumped |= FLOW.iter().any(|&o| op.is(o));
        if op.is(Opcode::AddMana) {
            return !jumped;
        }
        let reads = [Opcode::Ret, Opcode::PoolCount, Opcode::Sub, Opcode::Max];
        let plain = |o: &Opcode| op.is(*o);
        FLOW.iter().any(plain)
            || reads.iter().any(plain)
            || waits(prog, ab, op)
            || life && (op.is(Opcode::GainLife) || READS.iter().any(plain))
    })
}

/// A jump or a loop.
const FLOW: [Opcode; 6] = [
    Opcode::JumpIf,
    Opcode::JumpIfNot,
    Opcode::Jump,
    Opcode::ForEachObj,
    Opcode::ForEachSeat,
    Opcode::Next,
];

/// What a condition on a gain of life, or its amount, is read with, and the marks around what happens
/// at once: they change nothing.
const READS: [Opcode; 14] = [
    Opcode::BatchOpen,
    Opcode::BatchClose,
    Opcode::Load,
    Opcode::Add,
    Opcode::Mul,
    Opcode::Min,
    Opcode::Eq,
    Opcode::Ne,
    Opcode::Lt,
    Opcode::Le,
    Opcode::Count,
    Opcode::CountCounters,
    Opcode::Get,
    Opcode::Test,
];

/// Whether the effect of `ab` gives a player life, and then whether that could be the player who
/// activates it: anyone but each opponent in turn.
pub(super) fn heals(ab: &Ability<'_>) -> Option<bool> {
    let ops = ab.effect.ops;
    if !ops.iter().any(|o| o.is(Opcode::GainLife)) {
        return None;
    }
    // Engine point (wrong): with a gain of life the mana of an ability is not known.
    if gx_state::mutant::on("judge-life-given-hides-the-mana") {
        return None;
    }
    // Engine point (wrong): the life is thought to be of no use.
    if gx_state::mutant::on("judge-life-given-is-of-no-use") {
        return Some(false);
    }
    let args = |o: &Op| Instr::decode(*o).ok().map(|i| i.args);
    let others = |r: u8| {
        ops.iter().filter(|o| o.is(Opcode::ForEachSeat)).any(|o| {
            args(o).is_some_and(|a| a[0] == Arg::Reg(r) && a[1] == Arg::Imm(seats::OPPONENTS))
        })
    };
    let mut gains = ops.iter().filter(|o| o.is(Opcode::GainLife));
    Some(!gains.all(|o| matches!(args(o), Some([Arg::Reg(r), ..]) if others(r))))
}

/// Whether `op` sets up a trigger that adds no mana, or keeps the source from untapping in a later
/// untap step (CR 502.3).
fn waits(prog: &dyn Program, ab: &Ability<'_>, op: Op) -> bool {
    let Ok(ins) = Instr::decode(op) else {
        return false;
    };
    match (ins.op, ins.args) {
        (Opcode::AddCounters, [Arg::Ctx(Slot::Source), ..]) => ab.tap && puts(ab),
        (Opcode::Designate, [Arg::Ctx(Slot::Source), Arg::Imm(id), _]) => {
            [OBJ_SKIP_UNTAP, OBJ_SKIP_YOUR_UNTAP]
                .map(u16::from)
                .contains(&id)
        }
        (Opcode::Delay, [Arg::Imm(part), Arg::Imm(delayed::PROGRAM), _]) => silent(prog, ab, part),
        (Opcode::Reflex, [Arg::Imm(arg), ..]) if arg & delayed::PART != 0 => {
            silent(prog, ab, arg & 0xff)
        }
        _ => false,
    }
}

/// Whether the effect of `ab` puts counters on its own source, and `{T}` lets it do so once. What could
/// feel them is noted ([`Asked::puts`](super::Asked)).
pub(super) fn puts(ab: &Ability<'_>) -> bool {
    let own = |i: Instr| matches!(i.args.first(), Some(Arg::Ctx(Slot::Source)));
    let is = |o: &Op| o.is(Opcode::AddCounters) && Instr::decode(*o).is_ok_and(own);
    // Engine point (CR 605.3b, wrong): with such a part the mana is not known.
    ab.tap && ab.effect.ops.iter().any(is) && !gx_state::mutant::on("judge-counter-hides-the-mana")
}

/// Whether the trigger that part `part` of the effect of `ab` grants is known and adds no mana.
fn silent(prog: &dyn Program, ab: &Ability<'_>, part: u16) -> bool {
    let part = u8::try_from(part).ok();
    let part = part.and_then(|k| prog.part(ab.effect.routine, k));
    let id = part.filter(|p| p.op == Part::GrantTrigger).map(|p| p.arg);
    let row = id.and_then(|id| prog.trigger_by_routine(u16::try_from(id).ok()?));
    row.is_some_and(|t| !t.effect.ops.iter().any(|o| o.is(Opcode::AddMana)))
}
