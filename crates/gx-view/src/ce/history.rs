//! Static scopes that read the per-object this-turn history flags
//! (`gx_state::facts`; CR 400.7, 508.6, 611.3a).

use super::delta::entry_at_bytes;
use super::part::Program;
use super::{entry_from_bytes, scope_filter};
use gx_prog::filter::Filter;
use gx_state::event::facet;

/// Whether filter `f` reads a history flag through the facts word
/// (`DESIGNATION`), or a link row of the object: the turn's mark of counters put on it (CR 122.6), or
/// its pair (CR 702.95b), or the players in whose last turn it attacked (CR 508.1), or the damage it
/// has dealt (CR 120.2a), or a sticker on it (CR 123.4); or what the source of the filter chose, in a
/// program where that changes (CR 607.2d).
pub(super) fn reads_history(prog: &dyn Program, f: &Filter) -> bool {
    f.self_reads & facet::DESIGNATION != 0 && f.reads_turn_history()
        || f.reads_counters_put()
        || f.reads_pair()
        || f.last_attack().is_some()
        || f.has_dealt() != 0
        || f.stickers() != 0
        || f.needs & gx_prog::filter::needs::CHOSEN != 0 && prog.keeps_choices()
}

/// Whether some static entry's scope reads the history flags: which objects
/// it reaches moves with them, and not only what it does to them.
#[cold]
pub(crate) fn history_scoped(prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    prog.has_part_filters()
        && (0..n).any(|i| {
            let e = entry_from_bytes(entry_at_bytes(ents, i));
            scope_filter(prog, &e).is_some_and(|f| reads_history(prog, f))
        })
}
