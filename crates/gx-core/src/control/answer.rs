//! `gx-core::control::answer`: `apply`'s answer step, all or nothing (part
//! of `control`'s module map row; 04 "Algorithms", "apply").
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).

use gx_state::event::{EmitError, Guard, commit_guard, guard, undo_guard};
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::rng::ChanceSource;

use super::{
    Ctx, Decision, DecisionKind, FrameKind, FrameRef, GameStore, StepError, legal, resume, stall,
};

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
    // Snapshot before `legal::try_nth` (which pulls `SbaCand`): a raw `emit`,
    // SBA candidate, or pending trigger injected while this priority decision
    // was open leaves `SbaCand` stale/non-empty or `pending_free` non-full, so
    // a pass must re-run CR 117.5.
    let clean_pass = posing.kind == FrameKind::Priority
        && gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::SbaCand)
        && gx_view::derive::Buffer::view(&*cx.d)
            .sba_cand
            .get(0..4)
            .is_some_and(|b| b == [0; 4])
        && cx.g.regions().pending_free.iter().all(|&w| w == u32::MAX);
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
        Some(c) => {
            #[cfg(debug_assertions)]
            cached_is_listed(cx, posing, dec.kind, index, c);
            c
        }
        None => legal::try_nth(cx, posing, dec.kind, index as u32)?.ok_or(StepError::OutOfRange)?,
    };
    legal::clear_tag(cx.env.legal_tag);
    answer_atomic(cx, dec, posing, code, clean_pass)
}

/// Debug builds only (04 "Invariants and verify"): a code `apply` read from
/// the cached list for entry `index` is not another entry of this state's
/// list. A caller that copies a sibling state into a store in place without
/// [`legal::clear_tag`] (04 "Flow") leaves another state's list under a tag
/// that matches, and its entry `index` can be another option this state
/// offers: answering it would take an option the seat did not pick. A code
/// this state does not list at all is left to the answer's own checks (tests
/// poison the cache that way to reach those refusals); a listing that stalls
/// on capacity checks nothing, nor does a wrong engine (`mutant::any`), which
/// writes behind posed lists on purpose. One listing up to `index` per cached answer;
/// the whole list only when that entry differs.
#[cfg(debug_assertions)]
fn cached_is_listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    posing: FrameRef,
    kind: super::DecisionKind,
    index: u16,
    c: u32,
) {
    if gx_state::mutant::any() {
        return;
    }
    let Ok(listed) = legal::try_nth(cx, posing, kind, u32::from(index)) else {
        return;
    };
    if listed == Some(c) {
        return;
    }
    let mut k = 0u32;
    while let Ok(Some(other)) = legal::try_nth(cx, posing, kind, k) {
        assert!(
            other != c,
            "apply read a cached code {c:#x} for entry {index} that this state lists at entry {k} \
             (entry {index} is {listed:x?}): a caller copied a state into the store in place \
             without legal::clear_tag (04 \"Flow\")"
        );
        k += 1;
    }
}

/// Mark-buffer headroom for an unguarded priority pass under an open mark
/// (`ChoiceMade` 16 B, optional mutant `FrameSet` 16 B, `FrameSet` 16 B,
/// `next_batch` 16 B, `PriorityTo` 16 B).
const PASS_MARK_ROOM: usize = 128;

/// Mark-buffer headroom for an unguarded priority cast or activation under an
/// open mark (`on_answer` 16 B, `ChoiceMade` 16 B, `FullMark` up to 32 B,
/// `FramePush` up to 72 B, `count_answer` 16 B).
const OWN_MARK_ROOM: usize = 256;

/// `ChoiceMade` and the posing frame's `resume` as one unit (04 "apply";
/// D6): a resume that fails leaves the decision
/// pending and the store, the decision record and the `Full` log as they
/// were. The guard is a savepoint under an open mark (a search `Undo` or a
/// `Cast` mark), else a mark of its own, closed when the resume returns. A
/// resume that opens a mark of its own as its last write (`cast::begin`,
/// CR 601.2a; `activate::begin`, 602.2a) leaves the guard mark under it,
/// where it cannot close (marks are a stack): the guard is undone and the
/// answer runs again unguarded, which repeats the same writes (no
/// nondeterminism), and those begins roll their own mark back on failure.
/// Such an answer skips the guard up front ([`opens_own_mark`]) when its
/// capacity checks pass: the guard there would always be undone and the
/// answer run twice. All or nothing holds there without it: `begin` is split
/// into its checks ([`prepare`], no writes, every refusal but capacity) and
/// its writes, whose capacity refusals [`opens_own_mark`] rules out first.
fn answer_atomic<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    posing: FrameRef,
    code: u32,
    clean_pass: bool,
) -> Result<(), StepError> {
    if fast_pass(cx, dec, posing, code) {
        cx.answer(dec.frame, code)?;
        super::loops::on_answer_and_count(cx, dec, code)?;
        return super::priority::resume_pass(cx, posing, dec, clean_pass);
    }
    if opens_own_mark(cx, posing, code) {
        // 04 "apply": `begin`'s checks run before any write, so a refused
        // code leaves the decision pending; the
        // action's own mark makes it all or nothing from its first write on,
        // and nothing between `ChoiceMade` and it can fail (below).
        let ready = prepare(cx, dec.seat, code)?;
        if !ready.burns() || !cx.g.regions().mb.is_open() {
            super::loops::on_answer(cx, dec, code)?;
            cx.answer(dec.frame, code)?;
            ready.open(cx)?;
            return super::loops::count_answer(cx, dec, code);
        }
    }
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(stall)?;
    let r = cx
        .answer(dec.frame, code)
        .and_then(|()| super::loops::on_answer_and_count(cx, dec, code))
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
        super::loops::on_answer(cx, dec, code)?;
        resume(cx, posing, dec, code)?;
        return super::loops::count_answer(cx, dec, code);
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m).map_err(|e| StepError::from(EmitError::Mark(e)))
}

/// Whether `code`, answering `posing`, is a priority pass whose writes
/// (`ChoiceMade`, `FrameSet`, `PriorityTo`) cannot fail once mark-buffer
/// headroom holds, so opening and committing a guard is skipped (04 "apply").
fn fast_pass<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    posing: FrameRef,
    code: u32,
) -> bool {
    use crate::legal::{class, class_of};
    use gx_state::store::d04_control_stack::FramePriority;
    if posing.kind != FrameKind::Priority
        || dec.kind != DecisionKind::Priority
        || class_of(code) != class::PASS
        || usize::from(posing.size) < FramePriority::SIZE
    {
        return false;
    }
    let r = cx.g.regions();
    !r.mb.is_open() || r.mb.free() >= PASS_MARK_ROOM
}

/// Whether `code`, answering `posing`, is a priority cast or activation
/// (CR 601.2a, 602.2a) whose `begin` opens its own undo mark and needs no
/// guard of its own: [`prepare`] makes every non-capacity check before any
/// write, and the only refusals after it are capacity ones, ruled out here
/// first (a mark level, record-buffer room when an enclosing mark is open,
/// and frame-stack room). A `Cast` that spends a per-turn permission
/// allowance (`burns`) still guards under an open mark.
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
    let room = !r.mb.is_open()
        || (r.mb.open_marks() < gx_state::journal::MAX_MARKS && r.mb.free() >= OWN_MARK_ROOM);
    room && used + CastFrame::SIZE <= r.frames.len() && r.control.depth < u8::MAX
}

/// `begin`'s checks for a priority cast or activation, writing nothing.
enum Ready {
    Cast(super::cast::Ready),
    Activate(super::activate::Ready),
}

impl Ready {
    #[inline(always)]
    fn burns(&self) -> bool {
        matches!(self, Self::Cast(r) if r.burns())
    }

    /// `begin`'s writes (its mark, then its frame).
    fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<(), StepError> {
        match self {
            Self::Cast(r) => super::cast::open(cx, r),
            Self::Activate(r) => super::activate::open(cx, r),
        }
    }
}

/// [`super::priority::resume`]'s dispatch for a cast or an activation, its
/// checks only ([`opens_own_mark`] has the class).
fn prepare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
) -> Result<Ready, StepError> {
    use crate::legal::{arg_of, class, class_of};
    let arg = arg_of(code);
    if class_of(code) == class::CAST {
        return super::cast::prepare(cx, seat, arg).map(Ready::Cast);
    }
    let (slot, i) = super::activate::split(arg);
    super::activate::prepare(cx, seat, slot, i).map(Ready::Activate)
}
