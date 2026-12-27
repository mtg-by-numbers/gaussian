//! The `Resolve` frame's answer to `COPY_STACK_OBJECT_TO` (CR 707.10d, 707.10e,
//! 115.9c): whether an object is a legal target of a copy of a spell, for each
//! of the spell's targets. Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md).

use super::suspend;
use crate::control::cast::splice;
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};
use crate::exec::{ExecError, Regs};
use crate::target;
use gx_state::event::stack_word;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

/// Legal: the frame re-enters the op at its pc, which makes the copy. Not legal:
/// it goes on at the next op with `dst` dead, so no copy exists (CR 707.10d).
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    [iter, aux]: [u64; 2],
) -> Result<Flow, StepError> {
    let ExecError::Legal {
        pc,
        spell,
        cand,
        dst,
    } = e
    else {
        return Err(StepError::NoGame);
    };
    // The copy is the resolving ability's controller's.
    let by = cx.read(f.at as usize + super::CTL, 1) as u8;
    if legal(cx, ObjRef::from_u32(spell), cand, by)? {
        return suspend(cx, f, regs, pc, [iter, aux]);
    }
    let mut regs = *regs;
    regs.dead |= 1 << dst;
    suspend(cx, f, &regs, pc + 1, [iter, 0])
}

/// Whether `cand` is a legal target for each target of the spell `o`, were it
/// chosen by seat `by` (a spell that left the stack has none).
fn legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cand: u32,
    by: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let stack = zone::stack(r.n);
    let Some(s) = r
        .slots
        .get(usize::from(o.slot))
        .filter(|s| s.zone == stack && s.incarnation == o.incarnation)
        .copied()
    else {
        return Ok(false);
    };
    let n = stack_word::run(s.targets_at).map_or(0, |(_, n)| n);
    let Some(spell) = prog.spell(s.card, s.face) else {
        return Ok(false);
    };
    let colours = target::stack_colours(cx, o.to_u32())?;
    let mut any = false;
    for i in 0..n {
        // The spliced texts' targets follow the spell's own (CR 702.47a).
        let Some(spec) = splice::spec_at(cx.g, prog, o, Some(&spell), i) else {
            break;
        };
        // Scoped wrong engine (CR 707.10d): any object is taken, legal or not.
        if !gx_state::mutant::on("copy-to-skips-legality")
            && !target::legal_from(cx, &spec, cand, (by, s.stack_source), colours, o.to_u32())?
        {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}
