//! Static scopes that read attachment state (equipped, enchanted, modified;
//! CR 700.9, 611.3a).

use super::delta::entry_at_bytes;
use super::part::Program;
use super::{entry_from_bytes, scope_filter};

/// Whether some static entry's scope filter reads the attachment state of the
/// object it tests: which objects it reaches moves with the attachments, and
/// with their controllers, types and phasing (CR 613.1d, 702.26b).
#[cold]
pub(super) fn worn_scoped(prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    prog.has_part_filters()
        && (0..n).any(|i| {
            let e = entry_from_bytes(entry_at_bytes(ents, i));
            scope_filter(prog, &e).is_some_and(|f| {
                f.reads_worn()
                    || f.reads_host()
                    || f.reads_blocked_by()
                    || f.holds(gx_prog::filter::atom::CONTROLLER_HAS)
            })
        })
}
