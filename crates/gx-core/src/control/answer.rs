//! `gx-core::control::answer`: `apply`'s answer step, all or nothing (part
//! of `control`'s module map row; 04 "Algorithms", "apply").
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).

use gx_state::event::{EmitError, Guard, commit_guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::rng::ChanceSource;

use super::{Ctx, Decision, FrameRef, GameStore, StepError, legal, resume, stall};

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
fn answer_atomic<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    posing: FrameRef,
    code: u32,
) -> Result<(), StepError> {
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
