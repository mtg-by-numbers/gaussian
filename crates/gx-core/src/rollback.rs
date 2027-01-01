//! One rollback path for `gx-core`: room for the kept events a mark holds
//! (CR 734.1; 03-events-journal "Undo marks", "Keep records").

use gx_state::event::{EmitError, EmitStore, Event};
use gx_state::journal::{FullLog, Journal, MarkError, MarkHandle, MarkOps, Mode};

/// Kept events one rollback can re-emit. A mark that holds more is a counted
/// `Capacity::KeepOut` stall, never a silent drop.
pub(crate) const KEPT_EVENTS: usize = 16;

/// Rolls back to mark `h` with room for [`KEPT_EVENTS`] kept events: the
/// caller's rollback path, so a concession (CR 104.3a) or an illegal action
/// never fails because nobody made room. Returns the seats (a mask) whose
/// departure came back with it: a caller that can take one back goes through
/// `control::leave::back_to`, which finds what triggers on them.
///
/// The buffer lives on this frame, off the caller's hot path: ordinary
/// rollbacks hold no kept event and this function is cold.
#[cold]
pub(crate) fn to_mark<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    h: MarkHandle,
) -> Result<u8, EmitError> {
    if J::MODE == Mode::Undo && g.regions().mb.has_caller_above(h) {
        return Err(EmitError::Mark(MarkError::NotNewest));
    }
    let mut keeps = [Event::ZERO; KEPT_EVENTS];
    let n = gx_state::event::rollback::<J, L, G>(g, d, log, h, &mut keeps, &[])?;
    if n == 0 {
        return Ok(0);
    }
    crate::control::leave::owe_rest::<J, L, G>(g, d, log, keeps.get(..n).unwrap_or(&[]))
}
