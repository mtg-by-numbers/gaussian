//! `gx-core::control::trigger::count`: a triggered ability's number of targets
//! read from the game as it goes on the stack (CR 603.3d, 601.2c;
//! `Program::trigger_count`).
//!
//! "Up to X target ..." where X is the source's times kicked, an event's amount
//! or a count of objects is a word of optional targets (`candidates::upto`)
//! spread over the places eight allows; the compiled routine starts with the
//! ops that compute X into one register (`gx_compile::routine::value::count_prefix`).
//! At each target decision of the word those ops run alone under
//! the stack object's context (as at resolution) and the register is read:
//! the places of the word at or past it are never asked, so the word ends there.
//! The count is a function of the game and the stack object, never kept: no
//! stored field, no layout.
//!
//! Cost: a trigger with no read count pays one `Program::trigger_count` read at a
//! target stage; a counted word runs its prefix once per place.

use gx_prog::spell::Trigger;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::cast::candidates::upto;
use super::super::resolve;
use super::{Ctx, GameStore, StepError};
use crate::exec::{Exec, ExecError, Routine, Work};

/// The target the word of target `i` of trigger `t` ends before, when `i` is
/// at or past the targets its read count allows (CR 601.2c); `None` when the
/// trigger reads no count, `i` is not in its word, or `i` is still asked.
pub(super) fn past<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, by): (ObjRef, (u8, u32)),
    t: &Trigger<'_>,
    (mask, i, n): (u16, usize, usize),
) -> Result<Option<usize>, StepError> {
    let prog = cx.env.derive.prog;
    let Some(read) = prog.trigger_count(t.effect.routine) else {
        return Ok(None);
    };
    let start = usize::from(read.start);
    let end = upto::word_end(mask, start, n);
    if !(start..end).contains(&i) {
        return Ok(None);
    }
    let have = read_count(cx, (o, by.0), (true, &t.effect), read)?;
    Ok((i - start >= have).then_some(end))
}

/// The count ops `read.from..read.to` of `effect`'s routine leave in `read.reg`
/// under stack object `o`'s context (`ability`: an ability's, else a spell's),
/// controlled by seat `by`; a negative count reads as 0. A spell and an
/// activated ability read it as their targets are chosen (CR 601.2c, 602.2b).
pub(in crate::control) fn read_count<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, by): (ObjRef, u8),
    (ability, effect): (bool, &gx_prog::spell::Spell<'_>),
    read: gx_prog::spell::CountRead,
) -> Result<usize, StepError> {
    read_count_of(cx, (o, by), (ability, effect), read, 0)
}

/// [`read_count`] with `first` in register 0 as the ops begin: the target that a number of an
/// activation's cost asks about (CR 601.2f), 0 for none.
pub(in crate::control) fn read_count_of<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, by): (ObjRef, u8),
    (ability, effect): (bool, &gx_prog::spell::Spell<'_>),
    read: gx_prog::spell::CountRead,
    first: u32,
) -> Result<usize, StepError> {
    let si = usize::from(o.slot);
    let prog = cx.env.derive.prog;
    let (ctx, _, _) = resolve::resolve_ctx(cx.g, prog, (Some(si), o), ability, by);
    let group = {
        let r = cx.g.regions();
        gx_state::event::emit::ability_group(r.slots, r.choices, si).map(|(at, _)| at)
    };
    let env = &mut *cx.env;
    let work = Work {
        staged: &mut *env.staged,
        payload: &mut *env.staging,
        derive: gx_view::derive::PullCx {
            prog,
            work: gx_view::derive::Work::work(&mut env.derive.work),
        },
    };
    let mut ex = Exec::new(ctx, work);
    ex.stack_obj = o.to_u32();
    ex.group = group;
    let n = usize::from(read.to);
    let ops = effect.ops.get(..n).ok_or(StepError::Exec(0))?;
    ex.pc = read.from;
    if let Some(r) = ex.regs.r.first_mut() {
        *r = first;
    }
    let rt = Routine {
        ops,
        consts: effect.consts,
    };
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, resolve::BUDGET);
    // The count ops have no `RET`: the run ends where they do.
    match r {
        Err(ExecError::Pc(p)) if usize::from(p) == n => {}
        _ => return Err(StepError::Exec(0)),
    }
    if gx_state::mutant::on("trigger-count-ignored") {
        return Ok(usize::MAX);
    }
    let v = ex.regs.r.get(usize::from(read.reg)).copied().unwrap_or(0);
    Ok(usize::try_from(v as i32).unwrap_or(0))
}
