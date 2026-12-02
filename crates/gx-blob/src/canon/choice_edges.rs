//! `gx-blob::canon::choice_edges`: `ObjRef` words held inside a stack
//! ability's `choices` pool run.

use gx_state::event::emit::stack_word;

/// Word offset of the departed source's `attached` host inside a source-LKI
/// snapshot run (`WORDS` in `gx-core::act::lki`: 12 `ChEntry` words precede
/// it).
const SNAP_HOST_WORD: usize = 12;

/// Length of a source-LKI snapshot run in `choices` (`SNAP_WORDS` in
/// `gx-core::act::lki`): 12 `ChEntry` words plus the host `ObjRef`.
const SNAP_WORDS: usize = SNAP_HOST_WORD + 1;

/// Index in `choices` of the `attached` host `ObjRef` inside a stack
/// ability's source-LKI snapshot, if `slots_choice_at` names a snapshot run.
///
/// Callers must check `slot.stack_source != 0` (only stack abilities carry
/// source-LKI snapshots). Length 13 (`SNAP_WORDS`) or 14 (`SNAP_WORDS + 1`,
/// with a trailing event-group word) is the only shape `act::lki::emit_snaps`
/// produces; a modal or divided ability's run is 1 to 5 words, so there is no
/// collision today (issue #1199 will extend the record and must revisit this).
#[inline]
pub(super) fn snap_host_at(slots_choice_at: u16, choices: &[u32]) -> Option<usize> {
    let (first, count) = stack_word::run(slots_choice_at)?;
    if count != SNAP_WORDS && count != SNAP_WORDS + 1 {
        return None;
    }
    let idx = first + SNAP_HOST_WORD;
    (idx < choices.len()).then_some(idx)
}
