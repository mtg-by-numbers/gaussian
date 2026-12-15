//! The quiet test of a source slot (`slots_moved`): a slot listed at the last
//! build whose entries a rebuild would write again byte for byte moves
//! nothing. A counter event on a source is the case it serves: a +1/+1 counter
//! (CR 122.1a) changes no replacement entry, and only a shield or a finality
//! counter (CR 122.1c, 122.1h) does, so the source's own entries are compared
//! with what the build would write now, not re-listed.

use super::build::{piled_defs, visible};
use super::codec::{entry_bytes, entry_from};
use super::counters::{finality_def, shield_damage_def, shield_destroy_def};
use super::{Layout, NIL, ReplEntry, commander_here, counters, entry_of, filter, qual, routine};
use super::{ReplDef, ReplIndex, commander::commander_def, everywhere, unearth::unearth_def};
use super::{class, flags};
use crate::ce::part::Program;
use crate::derive::Facts;
use gx_state::store::ObjRef;

/// The most entries one source is compared on; a source with more is moved.
const MAX: usize = 16;

/// Whether the entries listed for slot `si` (chain head `head`) are the ones a
/// rebuild writes now. Conservative (`false`) for a commander or an unearthed
/// permanent or a rebound spell, for a can't-lose entry (it reads the source's controller, which
/// the entries do not hold), and for a source of more than [`MAX`] entries.
pub(super) fn entries_kept(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (buf, lay): (&[u8], &Layout),
    (ch, copies): (&[u8], bool),
    si: usize,
    head: u16,
) -> bool {
    let Some(slot) = facts.slots.get(si) else {
        return false;
    };
    if commander_here(slot, facts.n)
        || super::unearth::unearth_here(facts, slot, si)
        || super::rebound::here(prog, facts, slot, si)
    {
        return false;
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    // Expected entries in the order a build adds them.
    let mut want = [[0u8; ReplEntry::SIZE]; MAX];
    let mut n = 0;
    if visible(prog, facts, ch, si, slot) {
        for def in piled_defs(prog, (copies, facts.piles), slot, ch, si) {
            let Some(w) = want.get_mut(n) else {
                return false;
            };
            *w = entry_bytes(&entry_of(def, src, NIL));
            n += 1;
        }
    }
    for def in counters::defs_of(facts, slot) {
        let Some(w) = want.get_mut(n) else {
            return false;
        };
        *w = entry_bytes(&entry_of(&def, src, NIL));
        n += 1;
    }
    // The chain lists the last entry added first.
    let mut at = head;
    for w in want.iter().take(n).rev() {
        if at == NIL {
            return false;
        }
        let i = usize::from(at);
        let Some(have) = buf.get(ReplEntry::SIZE * i..ReplEntry::SIZE * (i + 1)) else {
            return false;
        };
        let e = entry_from(have);
        if have != w || cant_lose(&e) {
            return false;
        }
        at = super::codec::u16_at(buf, lay.next() + 2 * i);
    }
    at == NIL
}

/// Whether entry `e` can set a can't-lose bit (`build::loss_drop`, read
/// against the source's controller).
fn cant_lose(e: &ReplEntry) -> bool {
    e.class() == class::CANT
        && e.flags() & flags::OPTIONAL == 0
        && e.source_filter == filter::ANY
        && matches!(e.qualifier, qual::ANY | qual::LOST)
        && e.routine == routine::code(routine::DROP, 0)
}

/// The entries the next source of `numbering_in_order` lists from `i`: its
/// definitions, then the counter rules entries.
pub(super) fn slot_step<'d>(
    defs: impl Iterator<Item = &'d ReplDef> + Clone,
    idx: &ReplIndex<'_>,
    n: usize,
    i: usize,
    src: u32,
) -> Option<usize> {
    let eq = |k: usize, d: &ReplDef| i + k < n && idx.entry(i + k) == entry_of(d, src, NIL);
    let mut step = 0;
    if defs.clone().next().is_some_and(|d0| eq(0, d0)) {
        let all = defs.clone().enumerate().all(|(k, d)| eq(k, d));
        step = all.then(|| defs.clone().count())?;
    } else {
        // CR 113.6: outside the battlefield, only the definitions that
        // function in every zone.
        let mut own = defs.filter(|d| everywhere::is(d));
        if own.next().is_some_and(|d| eq(0, d)) {
            let mut k = 1;
            for d in own {
                if !eq(k, d) {
                    return None;
                }
                k += 1;
            }
            step = k;
        }
    }
    // CR 122.1c, 122.1h: the counter rules entries, in this order, whichever
    // the permanent carries.
    for d in [shield_damage_def(), shield_destroy_def(), finality_def()] {
        step += usize::from(eq(step, &d));
    }
    step += usize::from(eq(step, &commander_def()));
    step += usize::from(eq(step, &unearth_def()));
    (step > 0).then_some(step)
}
