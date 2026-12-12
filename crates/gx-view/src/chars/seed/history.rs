//! What a dirty read of the whole board adds to R: the counted reach, and the
//! battlefield while a this-turn history flag may have moved a static's scope
//! (CR 611.3a; 06 "Static conditions").

use super::{ReachRead, Seeded, ce, counted_reach, counted_segment};
use crate::derive::{Facts, Parts, Program, dynamic};

/// Adds [`counted_reach`]'s slots to R. A history flag decides which objects a
/// scope that reads it reaches, so while a tally bit is set any permanent may
/// have joined or left one: the battlefield is walked then.
#[cold]
pub(super) fn counted(
    prog: &dyn Program,
    (facts, parts): (&Facts<'_>, &Parts<'_>),
    set: &mut [u32],
    words: usize,
    out: &mut Seeded,
) {
    let (orders, ents) = (&*parts.ce_orders, &*parts.ce_entries);
    if dynamic::history_moved(&parts.dr, orders, dynamic::live_seats(facts))
        && ce::history_scoped(prog, ents, ce::count_raw(orders))
    {
        if !out.nonempty {
            set.fill(0);
        }
        counted_segment(facts, set, out);
    }
    // CR 700.9, 611.3a: a scope that reads attachment state reaches a host
    // when an attachment attaches, leaves, phases or changes controller or
    // type, and the attachment's slot is the dirty one: any dirty slot walks
    // the battlefield, so every host is read again.
    if ce::special(orders) & ce::head::special::WORN_SCOPE != 0
        && out.nonempty
        && !gx_state::mutant::on("static-worn-not-rewalked")
    {
        counted_segment(facts, set, out);
    }
    let rd = ReachRead {
        facts,
        prog,
        chars: &*parts.chars,
    };
    counted_reach(rd, orders, ents, set, words, out);
}
