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
use gx_prog::part::Does;
use gx_prog::spell::{Ability, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::Op as Part;
use gx_view::derive::Program;

use super::super::{Ctx, GameStore, costs};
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
/// land without its last counter is ([`ends`]).
pub(in crate::control::activate) fn buries(ab: &Ability<'_>, op: Op) -> bool {
    if !ab.tap || !op.is(Opcode::Move) {
        return false;
    }
    // "MOVE source, #3, #2": to its owner's graveyard, sacrificed (`gx-compile::routine::sacrifice`).
    let ins = Instr::decode(op).map(|i| i.args);
    matches!(ins, Ok([Arg::Ctx(Slot::Source), Arg::Imm(3), Arg::Imm(2)]))
}

/// What becomes of the source of a mana ability as its effect resolves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control::activate) enum Ends {
    /// It stays.
    Stays,
    /// It is sacrificed: the cost takes its last counter.
    Goes,
    /// A payment could change that, or the effect asks for something else.
    Unsure,
}

/// What becomes of the source of `ab` in `slot`, which "remove a counter: add mana; with no counter left, sacrifice this"
/// sacrifices only once its cost has taken the last one (CR 605.3b, 701.21a). The counters are counted now: `far` says
/// that something else in this payment could put some there or take them.
#[inline]
pub(in crate::control::activate) fn ends<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    far: bool,
) -> Ends {
    // Most have no such cost, and no such effect.
    if !ab.tap || ab.costs.is_empty() || !ab.effect.ops.iter().any(|&op| buries(ab, op)) {
        return Ends::Stays;
    }
    counted(cx, slot, ab, far)
}

/// [`ends`] for a count of what mana abilities take: no other one of the payment moves the counters.
#[inline]
fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Ends {
    // Engine point (wrong): only what the cost says is read.
    if gx_state::mutant::on("source-that-ends-is-kept") {
        return Ends::Stays;
    }
    ends(cx, slot, ab, false)
}

/// Whether `ab` surely sacrifices its source in `slot` as it is used: as its cost, or since that takes the last
/// counter ([`ends`]). Every count of what a mana ability sacrifices asks here.
#[inline]
pub(in crate::control) fn sacrifices<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    costs::sacrifices_self(ab) || told(cx, slot, ab) == Ends::Goes
}

/// Whether the source of `ab` in `slot` can be gone once `ab` was used, wherever it goes: there is nothing to
/// use, give up or tap after that.
#[inline]
pub(in crate::control) fn uses_up<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    costs::removes_self(ab) || told(cx, slot, ab) != Ends::Stays
}

/// [`ends`] of an ability that can sacrifice its source.
#[cold]
#[inline(never)]
fn counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    far: bool,
) -> Ends {
    let mut takes = ab
        .costs
        .iter()
        .filter(|l| l.kind == leg::REMOVE_COUNTERS_SELF);
    let (Some(l), None) = (takes.next(), takes.next()) else {
        return Ends::Unsure;
    };
    let (n, kind) = costs::amount_kind(l.n);
    if far || !at_none(ab.effect.ops, kind) {
        return Ends::Unsure;
    }
    // Engine point (CR 605.3b, wrong): with counters to spare it is taken for gone too.
    let last = costs::have(cx, slot, kind) <= u32::from(n);
    if last || gx_state::mutant::on("counters-to-spare-end-the-source") {
        Ends::Goes
    } else {
        Ends::Stays
    }
}

/// Whether the one thing `ops` ask before the sacrifice is that no counter of `kind` is on the source: the `if` that
/// `gx-compile::routine::flow` writes, whose second arm is empty.
fn at_none(ops: &[Op], kind: u8) -> bool {
    let ins = |pc: usize| Instr::decode(*ops.get(pc)?).ok().map(|i| (i.op, i.args));
    let counts = |op: &Op| op.is(Opcode::CountCounters);
    let (Some(pc), 1) = (
        ops.iter().position(counts),
        ops.iter().filter(|o| counts(o)).count(),
    ) else {
        return false;
    };
    let (
        Some((_, [Arg::Reg(have), Arg::Ctx(Slot::Source), Arg::Imm(k)])),
        Some((Opcode::Load, [Arg::Reg(none), Arg::Imm(0), _])),
    ) = (ins(pc), ins(pc + 1))
    else {
        return false;
    };
    let Some((Opcode::Eq, [Arg::Reg(same), Arg::Reg(a), Arg::Reg(b)])) = ins(pc + 2) else {
        return false;
    };
    let (
        Some((Opcode::JumpIf, [Arg::Reg(on), Arg::Imm(then), _])),
        Some((Opcode::Jump, [Arg::Imm(end), ..])),
    ) = (ins(pc + 3), ins(pc + 4))
    else {
        return false;
    };
    k == u16::from(kind)
        && (a, b) == (have, none)
        && on == same
        && usize::from(then) == pc + 5
        && end > then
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

/// Whether `ab` can put a counter on something, as its cost or with its effect.
pub(in crate::control) fn puts_any(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.part().does == Does::Put)
        || ab.effect.ops.iter().any(|o| o.is(Opcode::AddCounters))
}

/// Whether the trigger that part `part` of the effect of `ab` grants is known and adds no mana.
fn silent(prog: &dyn Program, ab: &Ability<'_>, part: u16) -> bool {
    let part = u8::try_from(part).ok();
    let part = part.and_then(|k| prog.part(ab.effect.routine, k));
    let id = part.filter(|p| p.op == Part::GrantTrigger).map(|p| p.arg);
    let row = id.and_then(|id| prog.trigger_by_routine(u16::try_from(id).ok()?));
    row.is_some_and(|t| !t.effect.ops.iter().any(|o| o.is(Opcode::AddMana)))
}
