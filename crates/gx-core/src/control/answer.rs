//! `gx-core::control::answer`: `apply`'s answer step, all or nothing (part
//! of `control`'s module map row; 04 "Algorithms", "apply").
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).

use gx_state::event::{EmitError, Guard, commit_guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::rng::ChanceSource;

use super::{Ctx, Decision, FrameKind, FrameRef, GameStore, StepError, legal, resume, stall};

pub(super) fn answer_decision<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    tag: u32,
    index: u16,
) -> Result<(), StepError> {
    let dec = cx.decision()?.ok_or(StepError::NoDecision)?;
    if dec.tag != tag {
        return Err(StepError::Stale);
    }
    if index >= dec.count {
        return Err(StepError::OutOfRange);
    }
    let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
    let id = legal::Id {
        addr: legal::store_addr(cx.g),
        generation: tag,
        frame: dec.frame,
        seat: dec.seat,
        kind: dec.kind as u8,
    };
    let code = if legal::hit(cx.env.legal_tag, id, dec.count) {
        cx.env.legal.get(index as usize).copied()
    } else {
        None
    };
    let code = match code {
        Some(c) => c,
        None => legal::nth(cx, posing, dec.kind, index as u32).ok_or(StepError::OutOfRange)?,
    };
    legal::clear_tag(cx.env.legal_tag);
    answer_atomic(cx, dec, posing, code)
}

/// `ChoiceMade` and the posing frame's `resume` as one unit (04 "apply";
/// D6; REVIEW-main-1b83484 F3): a resume that fails leaves the decision
/// pending and the store, the decision record and the `Full` log as they
/// were. The guard is a savepoint under an open mark (a search `Undo` or a
/// `Cast` mark), else a mark of its own, closed when the resume returns. A
/// resume that opens a mark of its own as its last write (`cast::begin`,
/// CR 601.2a; `activate::begin`, 602.2a) leaves the guard mark under it,
/// where it cannot close (marks are a stack): the guard is undone and the
/// answer runs again unguarded, which repeats the same writes (no
/// nondeterminism), and those begins roll their own mark back on failure.
/// When no mark is open such an answer skips the guard up front
/// ([`opens_own_mark`]): the guard there would always be undone and the
/// answer run twice.
fn answer_atomic<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    posing: FrameRef,
    code: u32,
) -> Result<(), StepError> {
    if opens_own_mark(cx, posing, code) {
        // 04 "apply": the action's own mark makes it all or nothing from
        // its first write on, and nothing before it can fail (below).
        cx.answer(dec.frame, code)?;
        return resume(cx, posing, dec, code).map(|_| ());
    }
    let m = guard::<J, L, G>(cx.g, &*cx.log).map_err(stall)?;
    let r = cx
        .answer(dec.frame, code)
        .and_then(|()| resume(cx, posing, dec, code));
    if let Err(e) = r {
        undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
        return Err(e);
    }
    // A resume that opened a mark of its own (a cast or an activation
    // begins) cannot be committed under the guard: undo the guard and run
    // the answer again unguarded, so the mark buffer is byte-equal to an
    // unguarded answer (03 "Bare savepoints").
    let inner = match m {
        Guard::Save { sp, .. } => cx.g.regions().mb.open_marks() > sp.marks as usize,
        Guard::Mark(h) => (h.0 & 0xff) as usize + 1 != cx.g.regions().mb.open_marks(),
    };
    if inner {
        undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
        cx.answer(dec.frame, code)?;
        return resume(cx, posing, dec, code).map(|_| ());
    }
    commit_guard(cx.g, m).map_err(|e| StepError::from(EmitError::Mark(e)))
}

/// Whether `code`, answering `posing`, is a priority cast or activation
/// (CR 601.2a, 602.2a) whose `begin` opens its own undo mark with no mark
/// open, so the answer needs no guard of its own: `ChoiceMade` is the only
/// write before that mark, and the only refusals after it that `begin` does
/// not roll back are capacity ones, checked here first. With no mark open
/// nothing is journalled, so `ChoiceMade` cannot stall; a mark level is
/// free (`MAX_MARKS` is at least 1); the frame stack must hold the frame.
/// A listed code names a slot and, for an activation, an ability `begin`
/// accepts, as `legal` and `begin` run the same tests (05 "no dead end").
fn opens_own_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    code: u32,
) -> bool {
    use crate::legal::{class, class_of};
    use gx_state::store::d05_cast_resolve::CastFrame;
    if posing.kind != FrameKind::Priority
        || !matches!(class_of(code), class::CAST | class::ACTIVATE)
    {
        return false;
    }
    let r = cx.g.regions();
    let used = usize::from(r.control.used);
    !r.mb.is_open() && used + CastFrame::SIZE <= r.frames.len() && r.control.depth < u8::MAX
}
