//! Replay's read positions and the staged-word rules, moved out of
//! `replay.rs` (at its file-size line): how many staged words a row reads,
//! and which rows are control-stack bookkeeping.

use super::stamps::read_header;
use super::{ReplayError, ReplayStore};
use gx_state::event::emit::staged_len;
use gx_state::event::{Event, EventKind};
use gx_state::rng::{MAX_SHUFFLE, Tape};

/// Replay's read positions: the tape, the unread body words and the
/// shuffle buffer.
pub(super) struct Cursor<'a> {
    pub(super) tape: Tape<'a>,
    pub(super) bodies: &'a [u16],
    pub(super) order: [u16; MAX_SHUFFLE],
}

impl<'a> Cursor<'a> {
    /// Takes row `ev`'s staged entry (#439): its header must name the row's
    /// kind ([`ReplayError::StagedKind`]) and the word count the staging rule
    /// gives ([`ReplayError::StagedLength`]); a stream cut short is
    /// [`ReplayError::BodiesLeft`]. Returns the entry's words.
    pub(super) fn entry<St: ReplayStore>(
        &mut self,
        index: u32,
        ev: &Event,
    ) -> Result<&'a [u16], ReplayError> {
        let left = ReplayError::BodiesLeft {
            words: self.bodies.len() as u32,
        };
        let (&[lo, hi], words) = self.bodies.split_first_chunk::<2>().ok_or(left)?;
        let (kind, recorded) = read_header(lo, hi);
        if kind != ev.kind {
            return Err(ReplayError::StagedKind { index });
        }
        let rule = payload_words::<St>(ev, words).ok_or(ReplayError::BadRow { index })?;
        if recorded as usize != rule {
            return Err(ReplayError::StagedLength {
                index,
                recorded,
                rule: rule as u32,
            });
        }
        let (body, rest) = words.split_at_checked(rule).ok_or(left)?;
        self.bodies = rest;
        Ok(body)
    }
}

/// The staged payload words a row reads at its offset, as `emit` reads them,
/// or `None` for a row with none: `gx_state`'s one rule ([`staged_len`],
/// #439) with the store's locked-set width (`staged` is the payload from
/// the row's offset).
pub fn payload_words<St: ReplayStore>(ev: &Event, staged: &[u16]) -> Option<usize> {
    staged_len(ev.event_kind()?, ev, staged, St::SET_WORDS)
}

/// Whether `ev` reads its staged payload at `c` (library reorders) rather than `a`.
pub(super) fn payload_at_c(ev: &Event) -> bool {
    matches!(
        ev.event_kind(),
        Some(EventKind::LibraryOrder | EventKind::LibraryRandomBottom)
    )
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
