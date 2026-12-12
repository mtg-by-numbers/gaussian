//! What a dirty read of the whole board adds to R: the counted reach, and the
//! battlefield while a this-turn history flag may have moved a static's scope
//! (CR 611.3a; 06 "Static conditions").

use super::{ReachRead, Seeded, ce, counted_reach, counted_segment};
use crate::ce::part::static_cond;
use crate::ce::{NO_RECORD, flag, head};
use crate::derive::{Facts, Parts, Program, dynamic};
use gx_state::store::d06_layers::CeEntry;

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
        turn_moved: dynamic::turn_moved(orders, facts.active),
    };
    counted_reach(rd, orders, ents, set, words, out);
}

/// Whether full-walk entry `i` is one for its "during your turn" condition
/// alone (CR 102.1, 611.3a): it counts nothing. Its scope then reads each
/// object as any static's does, so a permanent joins or leaves it, or is
/// changed by it, only when that permanent is dirty, its source is, or
/// another player became active.
pub(super) fn turn_only(prog: &dyn Program, ents: &[u8], i: usize) -> bool {
    if ce::cond_at(ents, i) != static_cond::DURING_YOUR_TURN || ce::record_at(ents, i) != NO_RECORD
    {
        return false;
    }
    let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
    ce::part_of(prog, e.routine, e.part).is_some_and(|p| !p.op.is_pt_count())
}

/// Whether the walk of a full-walk board reads entries of objects outside R:
/// some entry counts or has a condition on the board, or a scope reads
/// attachments or the turn's history. [`turn_only`] entries read their
/// source's entry, which every walk loads.
pub(super) fn counts(prog: &dyn Program, orders: &[u8], ents: &[u8]) -> bool {
    ce::special(orders) & head::special::WORN_SCOPE != 0
        || ce::dyn_codes(orders) & head::dyn_code::TURN_HISTORY != 0
        || (0..ce::count_raw(orders)).any(|i| {
            ce::scope_flags_at(ents, i).1 & flag::FULL_WALK != 0 && !turn_only(prog, ents, i)
        })
}
