//! Class level bars and Case solve checks at resolution (CR 717.2, 719).

use super::*;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};

/// Whether the `RET` at `last`, where a routine ended, is the one its
/// intervening "if" leaves by when false (CR 603.4; `JUMP_IF rD, #next`,
/// `RET`, next:): the op before it jumps over it.
fn left_by_if(ops: &[Op], last: u16) -> bool {
    let before = last.checked_sub(1).and_then(|p| ops.get(usize::from(p)));
    before
        .and_then(|&op| Instr::decode(op).ok())
        .is_some_and(|i| {
            i.op == Opcode::JumpIf && matches!(i.args[1], Arg::Imm(t) if t == last + 1)
        })
}

/// What a resolved ability of a Class (CR 717.2a) or a Case (CR 720.3a) does last.
/// `ended` is the routine and the op it ended at.
#[inline]
pub(super) fn level_or_solve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, triggered): (Option<usize>, bool),
    (source, at): (u32, u16),
    ended: (&[Op], u16),
) -> Result<(), StepError> {
    if triggered && cx.env.derive.prog.has_cases() {
        apply_case_solve(cx, si, source, ended)?;
    } else if !triggered && cx.env.derive.prog.has_class_levels() {
        apply_class_level(cx, si, (source, at))?;
    }
    Ok(())
}

/// CR 717.2a, 717.2b: if the resolving activated ability is a Class level bar
/// (`up_to >= 2`) and its source permanent is still phased in on the
/// battlefield, raises the source's Class level designation to `up_to`.
fn apply_class_level<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: Option<usize>,
    (source, at): (u32, u16),
) -> Result<(), StepError> {
    let routine = si
        .and_then(|si| cx.g.regions().slots.get(si).map(|s| s.stack_ability))
        .unwrap_or(0);
    let (_, up_to) = cx.env.derive.prog.ability_level_req(routine);
    if up_to < 2 || gx_state::mutant::on("class-bar-gains-no-level") {
        return Ok(());
    }
    let src_ref = ObjRef::from_u32(source);
    let bf = zone::battlefield(cx.layout_seats());
    let on_bf = {
        let r = cx.g.regions();
        gx_state::store::resolve(r.slots, src_ref)
            .and_then(|i| r.slots.get(i as usize))
            .is_some_and(|s| s.zone == bf && s.status & gx_state::zone::status::PHASED_OUT == 0)
    };
    if on_bf {
        // CR 717.2a, 603.2: proposed through `act`, so a "becomes level N"
        // trigger hears it.
        let ev = Event::new(K::SetFace, 0)
            .with_a(source)
            .with_c(u32::from(up_to))
            .with_cause(gx_state::event::emit::face_change::CLASS_LEVEL);
        crate::control::step::propose_one(cx, at, ev)?;
        // CR 711.7 wrong engine: a Class's own level bar also puts a level
        // counter on it, as a leveler's does.
        if gx_state::mutant::on("class-bar-adds-level-counter") {
            let counter = Event::new(K::AddCounters, 0)
                .with_a(source)
                .with_c(1 << 8 | 11);
            crate::control::step::propose_one(cx, at, counter)?;
        }
    }
    Ok(())
}

/// CR 720.3a, 720.3b: if the resolving triggered ability is a Case "To solve"
/// trigger and its source permanent is still phased in on the battlefield and
/// unsolved, marks the source solved via `SetFace{SOLVE, 1}`. `ended` is the
/// routine and the op it ended at.
fn apply_case_solve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: Option<usize>,
    source: u32,
    ended: (&[Op], u16),
) -> Result<(), StepError> {
    // CR 603.4: a false "if" solves nothing.
    if left_by_if(ended.0, ended.1) && !gx_state::mutant::on("case-solve-ignores-if") {
        return Ok(());
    }
    let routine = si
        .and_then(|si| cx.g.regions().slots.get(si).map(|s| s.stack_ability))
        .unwrap_or(0);
    if !cx.env.derive.prog.trigger_solves_by_routine(routine)
        || gx_state::mutant::on("case-solve-skipped")
    {
        return Ok(());
    }
    let src_ref = ObjRef::from_u32(source);
    let bf = zone::battlefield(cx.layout_seats());
    let can_solve = {
        let r = cx.g.regions();
        gx_state::store::resolve(r.slots, src_ref)
            .and_then(|i| r.slots.get(i as usize))
            .is_some_and(|s| {
                s.zone == bf
                    && s.status & gx_state::zone::status::PHASED_OUT == 0
                    && !gx_state::event::emit::is_solved(s.ctl_base)
            })
    };
    if can_solve {
        let b = cx.batch()?;
        let ev = Event::new(K::SetFace, b)
            .with_a(source)
            .with_c(1)
            .with_cause(gx_state::event::emit::face_change::SOLVE);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}
