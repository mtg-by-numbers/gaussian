//! Seeding R, the slots a `chars` refresh walks (06 "Incremental behaviour"):
//! from the dirty summary, widened to every slot by the effects whose reach
//! a change can move.

use super::patch::STATUS_ONLY;
use super::{CeEntry, Op, RLIST, SLOT_INPUTS, ce, flag, layer};
use crate::derive::{self, Facts, Refresh};
use gx_state::event::emit::ce_scope;
use gx_state::zone;

/// Whether an affected object of a `ce` scope that is not a filter has a
/// dirty input: a locked set's members (611.2c; REVIEW-main F13: a set id is
/// not a slot index) or the one object an ObjRef scope names.
fn scope_dirty(
    f: &Facts<'_>,
    dr: &gx_state::event::DerivedRegions<'_>,
    scope: u32,
    s: usize,
) -> bool {
    let dirty = |o: usize| dr.dirty_slot(o) & SLOT_INPUTS != 0;
    if let Some(set) = ce_scope::set(scope) {
        let w = s / 32;
        let words = f.locked.get(set * w..(set + 1) * w).unwrap_or(&[]);
        return derive::members(words).any(dirty);
    }
    scope != ce_scope::NONE && f.resolve(scope).is_some_and(dirty)
}

/// `SPECIAL` header bits that always widen R to every slot: a live removal of
/// abilities (CR 613.1f), a layer-4 or layer-7 dependency pair (CR 613.8a), or
/// any full-walk entry (`flag::FULL_WALK`).
const WIDEN_ALWAYS: u32 = ce::head::special::REMOVE_ALL
    | ce::head::special::TYPES_REACHED
    | ce::head::special::PT_REACHED
    | ce::head::special::FULL_WALK_ANY;

/// Slow path of [`widen`] when a layer-2 control entry is live (rare):
/// checks seat status and walks entries for layer-2 control and dirty reach.
#[cold]
#[inline(never)]
fn widen_control(r: &Refresh<'_, '_, '_>, s: usize) -> bool {
    let orders: &[u8] = &*r.parts.ce_orders;
    let ents: &[u8] = &*r.parts.ce_entries;
    // CR 800.4a, 800.4b: a seat's left-mask change (departure or rollback)
    // can toggle any layer-2 control entry's effect on its members.
    if (0..r.facts.n)
        .any(|seat| r.parts.dr.dirty_seat(seat) & gx_state::event::facet::SEAT_STATUS != 0)
    {
        return true;
    }
    let mut dirty_reach = false;
    for i in 0..ce::count_raw(orders) {
        let src = ce::src_at(ents, i) as u16 as usize;
        let src_dirty = r.parts.dr.dirty_slot(src) & SLOT_INPUTS != 0;
        let (scope, flags) = ce::scope_flags_at(ents, i);
        // Only a layer-2 entry can change control, so only those decode.
        if ce::layer_at(ents, i) == layer::L2 {
            let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
            // A layer-2 control change moves its members between
            // controllers, which every "you control" filter reads: a dirty
            // source or affected object widens R to every slot (F18).
            if ce::part_of(r.prog, e.routine, e.part).map(|p| p.op) == Some(Op::Control)
                && (src_dirty || scope_dirty(r.facts, &r.parts.dr, e.scope, s))
            {
                return true;
            }
        }
        if flags & flag::FULL_WALK != 0 {
            return true;
        }
        if src_dirty && scope == ce_scope::NONE && flags & flag::CDA == 0 {
            // A new object's entries were never walked: nothing to compare.
            if !ce::added_src(orders, s, src) && controller_moved(r, src) {
                return true;
            }
            dirty_reach = true;
        }
    }
    dirty_reach
}

/// Common path of [`widen`] with entries and no layer-2 control entry:
/// intersects the dirty summary with `REACH_SRC` a 64-bit word at a time.
#[cold]
#[inline(never)]
fn widen_reach(r: &Refresh<'_, '_, '_>, s: usize) -> bool {
    let orders: &[u8] = &*r.parts.ce_orders;
    let dr = &r.parts.dr;
    let reach = ce::reach_src_words(orders, s);
    for k in 0..dr.slot_words() {
        let rw = reach.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        let mut m = dr.summary_word(k) & rw;
        while m != 0 {
            let si = 64 * k + m.trailing_zeros() as usize;
            m &= m - 1;
            if dr.dirty_slot(si) & SLOT_INPUTS != 0
                && !ce::added_src(orders, s, si)
                && controller_moved(r, si)
            {
                return true;
            }
        }
    }
    false
}

/// Whether the entries' reach can have moved objects outside the dirty slots
/// (06 "Incremental behaviour"), so R is every slot.
///
/// A removal of abilities, a layer-2 control change near a dirty object and a
/// full-walk entry always widen it. An entry that reaches other objects by
/// filter widens it when its source's controller (the "you" of its filter)
/// may differ from the one `chars` last walked with: the source's committed
/// controller against the store's, and any control effect in play. A source
/// that is dirty only because other views have not yet consumed a facet
/// (`takeable`) keeps its controller, so it widens nothing.
#[inline]
fn widen(r: &Refresh<'_, '_, '_>, s: usize) -> bool {
    let orders: &[u8] = &*r.parts.ce_orders;
    let special = ce::special(orders);
    if special & (WIDEN_ALWAYS | ce::head::special::CONTROL_ENTRY) != 0 {
        return special & WIDEN_ALWAYS != 0 || widen_control(r, s);
    }
    if ce::count_raw(orders) == 0 {
        return false;
    }
    widen_reach(r, s)
}

/// The controller layer 0 seeds for `slot` (CR 110.2, 613.1b): its base,
/// the low nibble of `ctl_base` less one, while the store controller
/// follows a control effect away from it; else the store's. The high
/// nibble is reserved (D8).
pub(super) fn base_controller(slot: &gx_state::store::d01_store_identity_zones::Slot) -> u8 {
    match slot.ctl_base & 0xF {
        0 => slot.controller(),
        b => b - 1,
    }
}

/// Whether source slot `src` may have a different layer-2 controller (or
/// lost its abilities) than its committed `chars` entry says. It is asked
/// only with no control entry in play (one widens R anyway), so the
/// layer-2 controller is the layer-0 one ([`base_controller`]), not the
/// store's, which lags until the control follow syncs it.
fn controller_moved(r: &Refresh<'_, '_, '_>, src: usize) -> bool {
    let Some(slot) = r.facts.slots.get(src) else {
        return true;
    };
    let old = super::entry_at(r.parts.chars, src);
    old.controller() != base_controller(slot) || old.flags & super::ch_flag::LOST_ALL != 0
}

/// Slots of the status-only patch a seed can hold.
const PATCHES: usize = 8;

/// What [`seed`] found besides R's set: the slots that need only a status
/// patch (they are not in R), and R's members when there are few.
pub(super) struct Seeded {
    /// R is every slot.
    pub all: bool,
    /// R has a member.
    pub nonempty: bool,
    /// Slots dirty in status facets alone ([`STATUS_ONLY`]).
    pub patch: [u16; PATCHES],
    /// How many of `patch`.
    pub patches: usize,
    /// R's members, when there are at most [`RLIST`] and no added entry's
    /// reach was put in R.
    pub list: [u16; RLIST],
    /// How many of `list`; 0 when R is read from its set.
    pub listed: usize,
}

/// Puts the source of every layer-2 entry in R ([`seed`], W6-2) and lists
/// it when R is listed. True when the list overflowed.
fn layer2_sources(
    ents: &[u8],
    orders: &[u8],
    set: &mut [u32],
    out: &mut Seeded,
    lists: bool,
) -> bool {
    let s = 32 * set.len();
    let mut over = false;
    for i in 0..ce::count_raw(orders) {
        let l = ce::layer_at(ents, i);
        if l > layer::L2 {
            break;
        }
        let src = ce::src_at(ents, i) as u16 as usize;
        if l < layer::L2 || src >= s || derive::has(set, src) {
            continue;
        }
        derive::put(set, src, true);
        match out.list.get_mut(out.listed) {
            Some(at) if lists => {
                *at = src as u16;
                out.listed += 1;
            }
            _ => over = true,
        }
    }
    over
}

/// Seeds R (set 0 of `sets`) and the status patches.
pub(super) fn seed(r: &mut Refresh<'_, '_, '_>, full: bool) -> Seeded {
    let s = r.parts.dr.s;
    let words = s / 32;
    let view_full = full || widen(r, s);
    let hi = r.parts.dr.high();
    let mut out = Seeded {
        all: view_full,
        nonempty: view_full && hi > 0,
        patch: [0; PATCHES],
        patches: 0,
        list: [0; RLIST],
        listed: 0,
    };
    let added = ce::changed(r.parts.ce_orders);
    // Listing R pays back only when many entries test their members against it.
    // An added seed discards its list, so it is never written.
    let lists = !added && ce::count_raw(r.parts.ce_orders) > 4;
    let facts = r.facts;
    let set = r.work.sets.get_mut(..words).unwrap_or(&mut []);
    // A full R is every slot below `derived`'s mark (01 "Slot high-water
    // mark"); no slot at or past it is ever dirty, so the walks below stop
    // there (REVIEW F23: a one-slot refresh costs the slots in use, not S).
    set.fill(0);
    if view_full {
        for (k, w) in set.iter_mut().enumerate().take(hi.div_ceil(32)) {
            let below = hi.saturating_sub(32 * k).min(32) as u32;
            *w = u32::MAX >> (32 - below);
        }
    }
    if !view_full {
        // R from the dirty summary (03 "Incremental behaviour"): only the
        // slots it names can hold a dirty input, a word of 64 at a time.
        let dr = &r.parts.dr;
        let mut over = false;
        for k in 0..dr.slot_words() {
            let mut m = dr.summary_word(k);
            while m != 0 {
                let si = 64 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                let dirty = dr.dirty_slot(si) & SLOT_INPUTS;
                if dirty == 0 {
                    continue;
                }
                // A status-only change rewrites one field, not a walk (an
                // added entry's reach, `added`, walks every slot it names).
                if dirty & !STATUS_ONLY == 0
                    && !added
                    && facts.slots.get(si).is_some_and(|x| x.zone != zone::NONE)
                    && let Some(at) = out.patch.get_mut(out.patches)
                {
                    *at = si as u16;
                    out.patches += 1;
                    continue;
                }
                derive::put(set, si, true);
                out.nonempty = true;
                if lists {
                    match out.list.get_mut(out.listed) {
                        Some(at) => {
                            *at = si as u16;
                            out.listed += 1;
                        }
                        None => over = true,
                    }
                }
            }
        }
        // The slots static entries added since the last walk may reach.
        if added {
            for si in ce::delta_slots(r.parts.ce_orders, s) {
                derive::put(set, si, true);
                out.nonempty = true;
            }
        }
        // Layer 2's sources (CR 613.1b): a control effect's "you" is its
        // source's controller as the layers stand when it applies, which an
        // effect later in layer 2 may change, so only a walked entry holds
        // it. A walk with any member walks them too, as the full walk does:
        // both read the same walked value (06 "The walk over R", W6-2).
        // Only a source another control entry can reach may have a walked
        // controller that differs from its committed one (#353): the header
        // bit says whether one exists, so one control effect adds nothing.
        let reached = ce::special(r.parts.ce_orders) & ce::head::special::CONTROL_REACHED != 0;
        if out.nonempty && reached {
            over |= layer2_sources(r.parts.ce_entries, r.parts.ce_orders, set, &mut out, lists);
        }
        if over || added {
            out.listed = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ce::part::NoProgram;
    use crate::derive::{Buffer, Source, Work};
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::n4::{Derived, Store};

    /// Seeds a fresh n4 world after `setup` poked its `ce_orders` and
    /// `ce_entries`; returns what [`seed`] found and whether `slot` is in R.
    fn seeded(full: bool, setup: impl FnOnce(&mut [u8], &mut [u8]), slot: usize) -> (Seeded, bool) {
        let g = Store::EMPTY;
        let mut d = Derived::ZERO;
        let mut x = Scratch::ZERO;
        let facts = g.facts();
        let mut parts = d.parts();
        let mut work = x.walk_parts();
        setup(&mut *parts.ce_orders, &mut *parts.ce_entries);
        let mut r = Refresh {
            facts: &facts,
            parts: &mut parts,
            prog: &NoProgram,
            work: &mut work,
            full,
            take_seat: 0,
            take_slot: 0,
        };
        let out = seed(&mut r, full);
        let in_r = derive::has(r.work.sets, slot);
        (out, in_r)
    }

    /// An empty store (high-water mark 0) has no slot to walk: a full seed
    /// leaves R empty (#357).
    #[test]
    fn full_seed_of_an_empty_store_is_empty() {
        let (out, _) = seeded(true, |_, _| {}, 0);
        assert!(out.all);
        assert!(!out.nonempty);
    }

    /// Five layer-2 entries sourced by slots 5 to 9 (so R would be listed),
    /// all added since the last walk, with one delta slot, 3, and a control
    /// entry another can reach.
    fn added_layer2(orders: &mut [u8], ents: &mut [u8]) {
        let n = 5usize;
        orders[ce::head::COUNT..ce::head::COUNT + 2].copy_from_slice(&(n as u16).to_le_bytes());
        orders[ce::head::FLAGS..ce::head::FLAGS + 2]
            .copy_from_slice(&ce::head::CHANGED.to_le_bytes());
        orders[ce::head::SPECIAL..ce::head::SPECIAL + 4]
            .copy_from_slice(&ce::head::special::CONTROL_REACHED.to_le_bytes());
        orders[ce::head::DELTA] = 1 << 3;
        for i in 0..n {
            let at = CeEntry::SIZE * i;
            ents[at..at + 4].copy_from_slice(&(5 + i as u32).to_le_bytes());
            ents[at + 15] = layer::L2;
        }
    }

    /// R seeded only by an added entry's delta slot still walks layer 2's
    /// sources (CR 613.1b), and an added seed lists nothing (#357).
    #[test]
    fn delta_only_seed_walks_layer2_sources_and_lists_nothing() {
        let (out, in_r) = seeded(false, added_layer2, 3);
        assert!(in_r && out.nonempty, "the delta slot");
        assert_eq!(out.listed, 0, "an added seed lists nothing");
        let (_, src) = seeded(false, added_layer2, 7);
        assert!(src, "a layer-2 source joins R with the delta slot");
    }
}
