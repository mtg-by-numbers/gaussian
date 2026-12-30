//! `gx-core::control::activate::question::after`: what a mana ability does besides its mana that no
//! payment under way can feel (CR 601.2g, 603.3, 603.12, 605.3b).
//!
//! A mana ability resolves at once, so what its effect does itself counts for the payment. A trigger
//! it sets up does not: a delayed or a reflexive one is put on the stack the next time a player
//! would get priority, which nobody does while a cost is paid. One that adds mana could be a mana
//! ability and resolve at once (CR 605.1b, 605.4a), so an ability that sets up such a one is not
//! read, nor one whose effect has any other part: a choice to give something up, a gain of life, a
//! counter.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::delayed;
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
    let mut jumped = false;
    ab.effect.ops.iter().all(|&op| {
        jumped |= op.is(Opcode::JumpIf) || op.is(Opcode::Jump);
        if op.is(Opcode::AddMana) {
            return !jumped;
        }
        let reads = [
            Opcode::Ret,
            Opcode::PoolCount,
            Opcode::Sub,
            Opcode::Max,
            Opcode::JumpIf,
            Opcode::Jump,
            Opcode::Load,
            Opcode::Eq,
            Opcode::Get,
            Opcode::CountCounters,
        ];
        reads.iter().any(|&o| op.is(o)) || buries(ab, op) || waits(prog, ab, op)
    })
}

/// Whether `op` sacrifices the source of `ab`, which its own `{T}` has tapped (CR 605.3b, 701.21a), as a
/// land without its last counter may be. What it added is in the pool by then, and the source could
/// not be used again.
fn buries(ab: &Ability<'_>, op: Op) -> bool {
    if !ab.tap || !op.is(Opcode::Move) {
        return false;
    }
    // "MOVE source, #3, #2": to its owner's graveyard, sacrificed (`gx-compile::routine::sacrifice`).
    let ins = Instr::decode(op).map(|i| i.args);
    matches!(ins, Ok([Arg::Ctx(Slot::Source), Arg::Imm(3), Arg::Imm(2)]))
}

/// Whether the source of `ab` may be sacrificed as its effect resolves ([`buries`]). A question holds it as one that
/// leaves, whether or not it does: nothing that needs it to stay counts on it.
pub(in crate::control::activate) fn may_bury(ab: &Ability<'_>) -> bool {
    ab.effect.ops.iter().any(|&op| buries(ab, op))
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
        (Opcode::Delay, [Arg::Imm(part), Arg::Imm(f), _]) if delayed::is_program(f) => {
            silent(prog, ab, part)
        }
        (Opcode::Reflex, [Arg::Imm(arg), ..]) if arg & delayed::PART != 0 => {
            silent(prog, ab, arg & 0xff)
        }
        _ => false,
    }
}

/// Whether the effect of `ab` puts counters on its own source, and `{T}` lets it do so once. What could
/// feel them is noted ([`Asked::puts`](super::Asked)).
pub(in crate::control::activate) fn puts(ab: &Ability<'_>) -> bool {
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
