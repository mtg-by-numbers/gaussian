//! `gx-core::control::activate::picks`: the picks of an X-bounded target word of an
//! activated ability (CR 601.2c, 602.2b, 107.3a), the twin of `cast::run`'s spell
//! side: a decision at the targets stage past the places is a pick, any other goes
//! on to `targets`.

use gx_state::store::ObjRef;

use super::super::cast::run::{self, Run};
use super::super::{Ctx, DecisionKind, FrameRef, GameStore, StepError};
use super::{CURSOR, OBJ, SEAT, targets};
use crate::legal::{Sink, arg_of, class, class_of};
use crate::target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// The frame's pick: the ability's spec for the word, its stack object, its run, the
/// cursor, and the (source, seat) that controls it.
#[allow(clippy::type_complexity)]
fn at_pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(gx_prog::spell::Target, ObjRef, Run, usize, (u32, u8))> {
    if f.pc != super::stage::TARGETS {
        return None;
    }
    let at = f.at as usize;
    let ab = super::frame_ability(cx, f)?;
    let run = run::of(cx, ab.effect.routine, at)?;
    let i = cx.read(at + CURSOR, 1) as usize;
    let spec = *ab.effect.targets.get(run.place)?;
    let by = (cx.read(at + OBJ, 4) as u32, cx.read(at + SEAT, 1) as u8);
    (i >= run.start).then(|| (spec, targets::stack_obj(cx, f), run, i, by))
}

/// The ability's decision list: a pick, else `targets::enumerate`.
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind == DecisionKind::Choose
        && let Some((spec, o, r, i, (src, seat))) = at_pick(cx, f)
    {
        return run::list(cx, (o, &r, i), (&spec, (seat, src)), sink);
    }
    targets::enumerate(cx, f, kind, sink)
}

/// Answers the ability's decision: a pick, else `targets::resume`.
pub(super) fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) == class::CHOOSE
        && let Some((spec, o, r, i, (src, seat))) = at_pick(cx, f)
    {
        let v = run::object_of(cx, arg_of(action), o.slot)?;
        let colours = target::source_colours(cx, src)?;
        // CR 115.3: a spec that reads the earlier targets reads them off the stack object.
        let q = if spec.filter.needs & gx_prog::filter::needs::TARGETS != 0 {
            o.to_u32()
        } else {
            src
        };
        let legal = target::legal_from(cx, &spec, v, (seat, src), colours, q)?;
        return run::pick(cx, (f.at as usize, CURSOR), (o, &r, i), (v, legal));
    }
    targets::resume(cx, f, action)
}
