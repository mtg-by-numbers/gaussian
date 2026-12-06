//! Unearth fact queries (CR 702.84a, 400.7).
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) and
//! [702-a-zone-permissions.md](../../../docs/rules/702-a-zone-permissions.md).
//!
//! Unearth's leave-the-battlefield exile redirect participates in `repl_index`
//! (`gx_view::repl_index::unearth`), so it orders with other replacement
//! effects via CR 616.1e and tracks single application via CR 614.5. This
//! helper lets `act::entering` detect unearthed battlefield departures during
//! batch staging without pulling `repl_index` on unrelated moves. The mark is
//! the `UNEARTHED` fact of the slot's facts word (D-ARCH1): one load.

use gx_state::facts;

/// Whether the slot whose facts word is `word` holds an unearthed permanent
/// (CR 702.84a). A new object starts with the fact clear (CR 400.7).
#[inline]
pub(crate) fn is_unearthed(word: u64) -> bool {
    facts::get(word, facts::UNEARTHED) != 0
}
