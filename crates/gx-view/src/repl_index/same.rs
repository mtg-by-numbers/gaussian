//! The quiet test of a source slot (`slots_moved`): a slot listed at the last
//! build whose entries a rebuild would write again byte for byte moves
//! nothing. A counter event on a source is the case it serves: a +1/+1 counter
//! (CR 122.1a) changes no replacement entry, and only a shield or a finality
//! counter (CR 122.1c, 122.1h) does, so the source's own entries are compared
//! with what the build would write now, not re-listed.

use super::build::{placed_defs, visible};
use super::codec::{entry_bytes, entry_from};
use super::counters::{finality_def, shield_damage_def, shield_destroy_def};
use super::{
    Layout, NIL, ReplEntry, commander_here, counters, entry_of, filter, of_component, qual, routine,
};
use super::{
    ReplDef, ReplIndex, commander::commander_def, everywhere, skip_step, unearth::unearth_def,
    yard_grant,
};
use super::{class, flags, given::Given};
use crate::ce::part::Program;
use crate::derive::Facts;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;

/// The most entries one source is compared on; a source with more is moved.
const MAX: usize = 16;

/// Appends `def`'s entry bytes into `want` at `*n`, returning `false` on overflow.
fn push_want(
    want: &mut [[u8; ReplEntry::SIZE]; MAX],
    n: &mut usize,
    (nth, def): (u8, &ReplDef),
    src: u32,
) -> bool {
    let Some(w) = want.get_mut(*n) else {
        return false;
    };
    *w = entry_bytes(&of_component(entry_of(def, src, NIL), nth));
    *n += 1;
    true
}

/// Fills `want` with the slot's own definitions (visible or off-battlefield).
fn collect_defs(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (ch, copies): (&[u8], bool),
    (si, slot, src): (usize, &Slot, u32),
    want: &mut [[u8; ReplEntry::SIZE]; MAX],
    n: &mut usize,
) -> bool {
    if visible(prog, facts, ch, si, slot) {
        let mut ok = placed_defs(prog, (copies, facts.patches), slot, ch, si)
            .filter(|(_, def)| everywhere::on_battlefield(def))
            .all(|def| push_want(want, n, def, src));
        if ok && skip_step::enabled(prog) {
            ok = skip_step::piled_defs(prog, (copies, facts.patches), slot, ch, si)
                .all(|def| push_want(want, n, (0, &def), src));
        }
        ok
    } else {
        let mut ok = everywhere::defs_of(prog, copies, slot, ch, si)
            .iter()
            .filter(|def| everywhere::active_off_bf(def, slot))
            .all(|def| push_want(want, n, (0, def), src));
        if ok
            && skip_step::enabled(prog)
            && skip_step::outlives_source()
            && slot.zone != gx_state::zone::NONE
        {
            ok = skip_step::piled_defs(prog, (copies, facts.patches), slot, ch, si)
                .all(|def| push_want(want, n, (0, &def), src));
        }
        ok
    }
}

/// Whether the entries listed for slot `si` (chain head `head`) are the ones a
/// rebuild writes now. Conservative (`false`) for a commander or an unearthed
/// permanent or a rebound spell, for a can't-lose entry (it reads the source's controller, which
/// the entries do not hold), and for a source of more than [`MAX`] entries.
pub(super) fn entries_kept(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (buf, lay): (&[u8], &Layout),
    (ch, copies): (&[u8], bool),
    (prev_mask, attractions, given): (u8, bool, Option<Given<'_>>),
    si: usize,
    head: u16,
) -> bool {
    let Some(slot) = facts.slots.get(si) else {
        return false;
    };
    if commander_here(slot, facts.n)
        || super::unearth::unearth_here(facts, slot, si)
        || super::rebound::here(prog, facts, slot, si)
        || (attractions && super::junkyard::here(prog, slot, facts.n))
        || yard_grant::has_grant_def(prog, facts, (ch, copies), si, slot)
        || (prev_mask != 0 && yard_grant::in_granted_yard(prev_mask, slot))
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
    if !collect_defs(
        prog,
        facts,
        (ch, copies),
        (si, slot, src),
        &mut want,
        &mut n,
    ) || !given.is_none_or(|g| {
        g.defs(slot, si)
            .all(|def| push_want(&mut want, &mut n, (0, &def), src))
    }) || !counters::defs_of(facts, slot)
        .into_iter()
        .all(|def| push_want(&mut want, &mut n, (0, &def), src))
    {
        return false;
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

/// Matches every definition in `iter` against `idx` starting at `0`.
fn match_defs<'d>(
    mut iter: impl Iterator<Item = &'d ReplDef>,
    eq: &impl Fn(usize, &ReplDef) -> bool,
) -> Option<usize> {
    let first = iter.next()?;
    if !eq(0, first) {
        return None;
    }
    let mut k = 1;
    for d in iter {
        if !eq(k, d) {
            return None;
        }
        k += 1;
    }
    Some(k)
}

/// The entries the next source of `numbering_in_order` lists from `i`: its
/// definitions, those it was given (graveyard-land dredge among them), then the
/// counter, commander and unearth rules entries.
pub(super) fn slot_step<'d>(
    defs: impl Iterator<Item = &'d ReplDef> + Clone,
    skips: impl Iterator<Item = ReplDef>,
    granted: impl Iterator<Item = ReplDef>,
    slot: &Slot,
    idx: &ReplIndex<'_>,
    (n, i): (usize, usize),
    src: u32,
) -> Option<usize> {
    let eq = |k: usize, d: &ReplDef| {
        let nth = idx.entry(i + k).reserve;
        i + k < n && idx.entry(i + k) == of_component(entry_of(d, src, NIL), nth)
    };
    let mut step = match_defs(defs.clone().filter(|d| everywhere::on_battlefield(d)), &eq)
        .or_else(|| match_defs(defs.filter(|d| everywhere::active_off_bf(d, slot)), &eq))
        .unwrap_or(0);
    for d in skips {
        if !eq(step, &d) {
            return None;
        }
        step += 1;
    }
    for d in granted {
        if !eq(step, &d) {
            return None;
        }
        step += 1;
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
