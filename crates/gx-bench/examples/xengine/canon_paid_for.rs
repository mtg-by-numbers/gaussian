//! The frame a triggered mana ability's payment is for, for `CanonSession::purpose_at` (split out of
//! `canon_decisions.rs`, which is at its line budget).

use gx_core::control::{FrameKind, FrameRef, activate, frame_at};

/// A triggered mana ability's colour (CR 605.4a) takes the purpose of what is paid for: the frame under each
/// `Activate` frame that is at its mana stage, down to the first that is not. `None` when a frame is missing.
pub(super) fn under_mana_ability(frames: &[u8], used: u16, mut f: FrameRef) -> Option<FrameRef> {
    while f.kind == FrameKind::Activate && f.pc == activate::stage::FOR_MANA {
        f = frame_at(frames, used, f.below)?;
    }
    Some(f)
}
