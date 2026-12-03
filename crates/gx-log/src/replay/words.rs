//! Replay's read positions and the staged-word rules (moved out of
//! `replay.rs`, which is at its file-size line): how many staged words a row
//! reads, and which rows are control-stack bookkeeping.

use super::ReplayStore;
use gx_state::event::emit::{
    NO_BODY, RECORD_WORDS as CE_RECORD_WORDS, SHIELD_WORDS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS,
    ce_scope, frame, pend, record_from_words,
};
use gx_state::event::{Event, EventKind};
use gx_state::rng::{MAX_SHUFFLE, Tape};

/// Replay's read positions: the tape, the unread body words and the
/// shuffle buffer.
pub(super) struct Cursor<'a> {
    pub(super) tape: Tape<'a>,
    pub(super) bodies: &'a [u16],
    pub(super) order: [u16; MAX_SHUFFLE],
}

/// Body words of a `FramePush` row (`c`'s size field, in 8-byte units, less
/// the frame header), as `emit` reads them.
fn body_words(ev: &Event) -> usize {
    (((ev.c() >> 8) & 0xfff) as usize * 8).saturating_sub(frame::HEADER) / 2
}

/// The staged payload words a row reads at its offset `a`, as `emit` reads
/// them, or `None` for a row with none: a `FramePush` body; a `CeAdd`
/// record, and its locked set when its scope names one (`staged` is the
/// payload from `a`); a `TriggerPend` record and its LKI images; a
/// `DelayedAdd` record (REVIEW-main F15).
pub fn payload_words<St: ReplayStore>(ev: &Event, staged: &[u16]) -> Option<usize> {
    match ev.event_kind()? {
        EventKind::FramePush if ev.a != NO_BODY => Some(body_words(ev)),
        EventKind::CeAdd => {
            let locked = record_from_words(staged)
                .and_then(|r| ce_scope::set(r.scope))
                .is_some();
            Some(CE_RECORD_WORDS + if locked { 2 * St::SET_WORDS } else { 0 })
        }
        EventKind::TriggerPend => {
            let lkis = usize::from(ev.cause & pend::SUBJECT_LKI != 0)
                + usize::from(ev.cause & pend::SOURCE_LKI != 0);
            let mut n = TRIG_RECORD_WORDS + lkis * TRIG_LKI_WORDS;
            if ev.cause & pend::GROUP != 0 {
                let count = usize::from(*staged.get(n)?);
                let per = 2 + usize::from(ev.cause & pend::GROUP_LKI != 0) * TRIG_LKI_WORDS;
                n += 1 + count * per;
            }
            Some(n)
        }
        EventKind::PendingLki => Some(TRIG_LKI_WORDS),
        EventKind::TargetLki => Some(TRIG_LKI_WORDS),
        EventKind::DelayedAdd => Some(TRIG_RECORD_WORDS),
        EventKind::ShieldAdd => Some(SHIELD_WORDS),
        // The header word and the slot ids it counts (`staged` starts at it).
        EventKind::LibraryOrder => staged.first().map(|h| 1 + usize::from(h & 0xff)),
        _ => None,
    }
}

/// A control-stack row, emitted without `next_batch` (module doc).
pub(super) fn frame_row(ev: &Event) -> bool {
    matches!(
        ev.event_kind(),
        Some(
            EventKind::FramePush
                | EventKind::FramePop
                | EventKind::FrameSet
                | EventKind::SetDecision
                | EventKind::ChoiceMade
        )
    )
}
