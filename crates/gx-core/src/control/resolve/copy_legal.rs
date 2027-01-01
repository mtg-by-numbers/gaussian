//! The `Resolve` frame's answer to `COPY_STACK_OBJECT_TO` (CR 707.10d, 707.10e,
//! 115.9c): whether an object is a legal target of a copy of a spell, for each
//! of the spell's targets. Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md).

use super::suspend;
use crate::control::cast::{run, splice};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};
use crate::exec::copy_original::original;
use crate::exec::{ExecError, Regs, UNCHOSEN};
use crate::target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;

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
        by,
        dst,
    } = e
    else {
        return Err(StepError::NoGame);
    };
    if legal(cx, ObjRef::from_u32(spell), cand, by)? {
        return suspend(cx, f, regs, pc, [iter, aux]);
    }
    let mut regs = *regs;
    regs.dead |= 1 << dst;
    suspend(cx, f, &regs, pc + 1, [iter, 0])
}

/// Whether `cand` is a legal target for each target of the spell `o`, were it
/// chosen by seat `by`. A spell that left the stack is judged as it last was
/// there (CR 608.2h).
fn legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cand: u32,
    by: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let group = crate::act::lki::resolving_group(cx.g);
    let Some(orig) = original(cx.g, group, o.to_u32()) else {
        return Ok(false);
    };
    // Engine point (CR 608.2h, 707.10d): wrong, a spell that left the stack gives no such copy.
    if orig.left() && gx_state::mutant::on("copy-to-of-a-departed-spell-lost") {
        return Ok(false);
    }
    let (was, n) = orig.run(cx.g);
    let Some((card, face, source)) = orig.face(cx.g) else {
        return Ok(false);
    };
    let Some(spell) = prog.spell(card, face) else {
        return Ok(false);
    };
    let colours = if orig.left() {
        crate::act::held_lki(cx.g, group, o.to_u32()).map_or(0, |e| chars::colours(&e))
    } else {
        target::stack_colours(cx, o.to_u32())?
    };
    let mut any = false;
    for (i, &t) in was.iter().enumerate().take(n) {
        // A mode not chosen, or an "up to" place left empty, has no target (CR 601.2c, 700.2c).
        if t == UNCHOSEN {
            continue;
        }
        // The picks of an "any number" word, else the spell's own places and, after them, the
        // spliced texts' (CR 601.2c, 702.47a).
        let pick = run::pick_spec(prog, &spell, i);
        let Some(spec) = pick.or_else(|| splice::spec_at(cx.g, prog, o, Some(&spell), i)) else {
            break;
        };
        // Scoped wrong engine (CR 707.10d): any object is taken, legal or not.
        if !gx_state::mutant::on("copy-to-skips-legality")
            && !target::legal_from(cx, &spec, cand, (by, source), colours, o.to_u32())?
        {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}
