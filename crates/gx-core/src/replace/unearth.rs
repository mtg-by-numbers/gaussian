//! Unearth link-mark queries (CR 702.84a, 400.7).
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) and
//! [702-a-zone-permissions.md](../../../docs/rules/702-a-zone-permissions.md).
//!
//! Unearth's leave-the-battlefield exile redirect participates in `repl_index`
//! (`gx_view::repl_index::unearth`), so it orders with other replacement
//! effects via CR 616.1e and tracks single application via CR 614.5. These
//! helpers let `act::entering` detect unearthed battlefield departures during
//! batch staging without pulling `repl_index` on unrelated moves.

use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;

use crate::control::activate::UNEARTHED_LINK;

/// Fast path: whether any link row is currently live in the store.
#[inline]
pub(crate) fn has_live_links(links_free: &[u32], len: usize) -> bool {
    !crate::control::step::none_used(links_free, len)
}

/// Whether `owner` (an exact `ObjRef` with incarnation, CR 400.7) owns a live
/// [`UNEARTHED_LINK`] record in `links`.
#[cold]
#[inline(never)]
pub(crate) fn is_unearthed(links: &[LinkedAbilityRecord], links_free: &[u32], owner: u32) -> bool {
    let len = links.len();
    for (w_idx, &word) in links_free.iter().enumerate() {
        let base = w_idx * 32;
        if base >= len {
            break;
        }
        let mut live = !word;
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let i = base + b;
            if i >= len {
                break;
            }
            if links
                .get(i)
                .is_some_and(|rec| rec.owner == owner && rec.link == UNEARTHED_LINK)
            {
                return true;
            }
        }
    }
    false
}
