//! Seeding R, the slots a `chars` refresh walks (06 "Incremental behaviour"):
//! from the dirty summary, widened to every slot by the effects whose reach a
//! change can move, or to the battlefield and the counting sources by a
//! counted size (CR 604.3).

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
        let r_words = w.min(dr.high().div_ceil(32));
        let words = f.locked.get(set * w..set * w + r_words).unwrap_or(&[]);
        return derive::members(words).any(dirty);
    }
    scope != ce_scope::NONE && f.resolve(scope).is_some_and(dirty)
}

/// `SPECIAL` header bits that always widen R to every slot: a live removal of
/// abilities (CR 613.1f) or a layer-4, layer-5 or layer-7 dependency pair (CR
/// 613.8a: the trial must see every object a provider reaches, not only dirty
/// slots). A full-walk entry ([`ce::head::special::FULL_WALK_ANY`]) widens R to
/// the battlefield and its own source instead ([`Reach::Battlefield`]).
const WIDEN_ALL: u32 = ce::head::special::REMOVE_ALL
    | ce::head::special::TYPES_REACHED
    | ce::head::special::COLOUR_REACHED
    | ce::head::special::PT_REACHED;

/// Slot facets a counted size or a full-walk static condition reads (CR
/// 604.3, 611.3a): zone, characteristics, statics, control, phasing,
/// designations (commanders) and counters. The status-only patch facets
/// must stay outside them, or a tap-only refresh on a counted board would
/// skip a walk that moves a count ([`seed`]).
const COUNT_READS: gx_state::event::facet::FacetSet = gx_state::event::facet::ZONE
    | gx_state::event::facet::INCARNATION
    | gx_state::event::facet::CHARS_BASE
    | gx_state::event::facet::CE
    | gx_state::event::facet::CONTROLLER
    | gx_state::event::facet::PHASING
    | gx_state::event::facet::FACE_DOWN
    | gx_state::event::facet::DESIGNATION
    | gx_state::event::facet::COUNTERS;
const _: () = assert!(COUNT_READS & STATUS_ONLY == 0);

/// What the entries' reach can add to R, on top of the dirty slots.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Nothing: R is the dirty slots and the added entries' reach.
    None,
    /// The battlefield segment and every full-walk entry's source: what a
    /// counted size reads (CR 604.3, 613.4a).
    Battlefield,
    /// Every slot.
    All,
}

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
            // A counted size reads the battlefield and its own source: R
            // widens to those, not to every slot (CR 604.3).
            continue;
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

/// What the entries' reach can have moved objects outside the dirty slots
/// (06 "Incremental behaviour"): [`Reach::All`] when R is every slot.
///
/// A removal of abilities, a layer-2 control change near a dirty object and a
/// dirty source whose controller moved widen it to every slot. An entry that
/// reaches other objects by filter widens it when its source's controller
/// (the "you" of its filter) may differ from the one `chars` last walked
/// with: the source's committed controller against the store's, and any
/// control effect in play. A source that is dirty only because other views
/// have not yet consumed a facet (`takeable`) keeps its controller, so it
/// widens nothing.
///
/// A full-walk entry (a counted size, `Op::SetPtCount` / `Op::ModPtCount`)
/// means [`Reach::Battlefield`]: the objects it counts are the battlefield's
/// and the counting object may be in any zone (CR 604.3), so R holds the
/// battlefield segment and the entry's source, not every used slot.
#[inline]
fn widen(r: &Refresh<'_, '_, '_>, s: usize) -> Reach {
    let orders: &[u8] = &*r.parts.ce_orders;
    // No entry, nothing to widen: the header's bits are clear (06 "Header
    // bits").
    if ce::count_raw(orders) == 0 {
        return Reach::None;
    }
    let special = ce::special(orders);
    if special & WIDEN_ALL != 0 {
        return Reach::All;
    }
    let all = if special & ce::head::special::CONTROL_ENTRY != 0 {
        widen_control(r, s)
    } else {
        widen_reach(r, s)
    };
    if all {
        return Reach::All;
    }
    // A dependency among layer-2 control entries (CR 613.8a) is decided by
    // whether one entry moves any battlefield object into another's set, so a
    // walk that sees only the dirty objects can order the pair differently
    // from a full walk: R holds the battlefield (#1622).
    if special & (ce::head::special::FULL_WALK_ANY | ce::head::special::CONTROL_REACHED) != 0 {
        return Reach::Battlefield;
    }
    Reach::None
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

/// Puts the source of every static layer-2 entry in R ([`seed`], W6-2) and
/// lists it when R is listed. Skips `CeRecord` entries (their controller comes
/// from the store record, never `walk[src]`) and sources at or past `hi`.
/// True when the list overflowed.
fn layer2_sources(
    ents: &[u8],
    orders: &[u8],
    set: &mut [u32],
    hi: usize,
    out: &mut Seeded,
    lists: bool,
) -> bool {
    let mut over = false;
    for i in 0..ce::count_raw(orders) {
        let l = ce::layer_at(ents, i);
        if l > layer::L2 {
            break;
        }
        if l < layer::L2 || ce::record_at(ents, i) != ce::NO_RECORD {
            continue;
        }
        let src = ce::src_at(ents, i) as u16 as usize;
        if src >= hi || derive::has(set, src) {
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

/// Clears `set` once on the first non-status-only dirty slot; cold so
/// `dirty_reach`'s hot loop stays free of inline `memset` spills.
#[cold]
#[inline(never)]
fn clear_set(set: &mut [u32]) {
    set.fill(0);
}

/// Fills R from the dirty summary (03 "Incremental behaviour"): only the
/// slots it names can hold a dirty input, a word of 64 at a time. A slot
/// dirty in status facets alone is patched rather than walked, unless an
/// entry was added (`added` walks every slot its reach names). Returns
/// whether R's list overflowed.
#[inline(always)]
fn dirty_reach(
    dr: &gx_state::event::DerivedRegions<'_>,
    facts: &Facts<'_>,
    set: &mut [u32],
    out: &mut Seeded,
    added: bool,
    lists: bool,
) -> bool {
    let mut over = false;
    let mut nonempty = out.nonempty;
    // The masks of a summary word's 64 slots, read once: most summary bits
    // name a slot dirty only in facets `chars` does not read, so the per-bit
    // test is the loop's whole cost and carries no bounds check (a short
    // last block reads the mask through `dirty_slot`, as before).
    let rows = dr.dirty.as_chunks::<8>().0;
    for k in 0..dr.slot_words() {
        let mut m = dr.summary_word(k);
        let block = rows
            .get(64 * k..64 * k + 64)
            .and_then(|b| <&[[u8; 8]; 64]>::try_from(b).ok());
        while m != 0 {
            let b = m.trailing_zeros() as usize;
            let si = 64 * k + b;
            m &= m - 1;
            let dirty = match block {
                Some(block) => block.get(b & 63).map_or(0, |w| u64::from_le_bytes(*w)),
                None => dr.dirty_slot(si),
            } & SLOT_INPUTS;
            if dirty == 0 {
                continue;
            }
            if dirty & !STATUS_ONLY == 0
                && !added
                && facts.slots.get(si).is_some_and(|x| x.zone != zone::NONE)
                && let Some(at) = out.patch.get_mut(out.patches)
            {
                *at = si as u16;
                out.patches += 1;
                continue;
            }
            if !nonempty {
                clear_set(set);
                nonempty = true;
            }
            derive::put(set, si, true);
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
    out.nonempty = nonempty;
    over
}

/// Drops the battlefield slots from the patch list: a counted size's R holds
/// the whole battlefield segment, so they are walked, not patched (CR 604.3).
#[cold]
fn drop_battlefield_patches(facts: &Facts<'_>, out: &mut Seeded) {
    let field = gx_state::zone::battlefield(facts.n);
    let mut kept = 0;
    for k in 0..out.patches {
        let si = out.patch.get(k).copied().unwrap_or(0);
        let on_field = facts
            .slots
            .get(usize::from(si))
            .is_some_and(|x| x.zone == field);
        if !on_field {
            if let Some(at) = out.patch.get_mut(kept) {
                *at = si;
            }
            kept += 1;
        }
    }
    out.patches = kept;
}

/// Adds what a live counted size reads (CR 604.3, 613.4a) to R: the
/// battlefield segment, whose walked types, controllers and subtypes
/// `pt_count` reads, and every full-walk entry's source, the counting object,
/// which may be in any zone. One pass over the segment and one over the
/// entries, in place of a walk of every used slot.
#[cold]
fn counted_reach(
    facts: &Facts<'_>,
    orders: &[u8],
    ents: &[u8],
    set: &mut [u32],
    stride: usize,
    out: &mut Seeded,
) {
    if !out.nonempty {
        set.fill(0);
    }
    let r_words = set.len();
    let field = gx_state::zone::battlefield(facts.n);
    for &si in gx_state::zone::segment(facts.order, facts.zones, facts.index, field) {
        derive::put(set, usize::from(si), true);
        out.nonempty = true;
    }
    for i in 0..ce::count_raw(orders) {
        let (scope, flags) = ce::scope_flags_at(ents, i);
        if flags & flag::FULL_WALK == 0 {
            continue;
        }
        derive::put(set, ce::src_at(ents, i) as u16 as usize, true);
        // The count is the whole battlefield's, so every member is re-walked
        // while it may have moved: a locked set's members (611.2c) and an
        // ObjRef's object keep it in any zone.
        if let Some(k) = ce_scope::set(scope) {
            let lock = facts
                .locked
                .get(k * stride..k * stride + r_words)
                .unwrap_or(&[]);
            for (w, &m) in set.iter_mut().zip(lock) {
                *w |= m;
            }
        } else if scope != ce_scope::NONE
            && let Some(o) = facts.resolve(scope)
        {
            derive::put(set, o, true);
        }
        out.nonempty = true;
    }
}

/// Seeds R (set 0 of `sets`) and the status patches.
pub(super) fn seed(r: &mut Refresh<'_, '_, '_>, full: bool) -> Seeded {
    let s = r.parts.dr.s;
    let words = s / 32;
    let reach = if full { Reach::All } else { widen(r, s) };
    let view_full = reach == Reach::All;
    let hi = r.parts.dr.high();
    let r_words = words.min(hi.div_ceil(32));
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
    // An added seed discards its list, so it is never written, and a
    // battlefield-sized R is read from its set.
    let lists = !added && reach != Reach::Battlefield && ce::count_raw(r.parts.ce_orders) > 4;
    let facts = r.facts;
    let set = r.work.sets.get_mut(..r_words).unwrap_or(&mut []);
    // A full R is every slot below `derived`'s mark (01 "Slot high-water
    // mark"); no slot at or past it is ever dirty, so the walks below stop
    // there (REVIEW F23: a one-slot refresh costs the slots in use, not S).
    if view_full {
        for (k, w) in set.iter_mut().enumerate() {
            let below = hi.saturating_sub(32 * k).min(32) as u32;
            *w = u32::MAX >> (32 - below);
        }
    } else {
        // A full-walk entry's counted objects are the battlefield's: a
        // status-only change there is walked with the rest of the segment.
        // R from the dirty summary (03 "Incremental behaviour").
        let mut over = dirty_reach(&r.parts.dr, facts, set, &mut out, added, lists);
        // A counted size (CR 604.3) reads the battlefield's zones, walked
        // types, controllers, subtypes and phasing, hand and graveyard sizes
        // and the departed seats; a full-walk static condition (CR 611.3a)
        // reads life, commanders and control. None reads a status-only facet
        // (tapped, combat, control-since, stack; [`COUNT_READS`]). So with no
        // other dirty slot, no added entry, no departure (CR 800.4a) and no
        // dirty dynamic-condition facet nothing a full walk reads moved: R
        // stays empty and the status-only slots are patched. Otherwise a
        // battlefield slot is walked with the counted size's segment, so its
        // patch is dropped.
        let counted = reach == Reach::Battlefield
            && (out.nonempty
                || added
                || (0..facts.n)
                    .any(|seat| r.parts.dr.dirty_seat(seat) & super::HEADER_INPUTS != 0)
                || crate::derive::dynamic::dirty(&r.parts.dr, r.parts.ce_orders, facts.n));
        if counted {
            drop_battlefield_patches(facts, &mut out);
        }
        // The slots static entries added since the last walk may reach.
        if added {
            for si in ce::delta_slots(r.parts.ce_orders, s) {
                if !out.nonempty {
                    set.fill(0);
                    out.nonempty = true;
                }
                derive::put(set, si, true);
            }
        }
        // A counted size (CR 604.3, 613.4a) adds the battlefield and the
        // counting objects to R.
        if counted {
            counted_reach(
                r.facts,
                r.parts.ce_orders,
                r.parts.ce_entries,
                set,
                words,
                &mut out,
            );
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
            over |= layer2_sources(
                r.parts.ce_entries,
                r.parts.ce_orders,
                set,
                hi,
                &mut out,
                lists,
            );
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

    /// Seeds a fresh n4 world with slot high-water mark `hi` after `setup`
    /// poked its `ce_orders` and `ce_entries`; returns what [`seed`] found and
    /// whether `slot` is in R.
    fn seeded_hi(
        full: bool,
        hi: usize,
        setup: impl FnOnce(&mut [u8], &mut [u8]),
        slot: usize,
    ) -> (Seeded, bool) {
        let g = Store::EMPTY;
        let mut d = Derived::ZERO;
        let mut x = Scratch::ZERO;
        let facts = g.facts();
        let mut parts = d.parts();
        parts.dr.raise_high(hi);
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
        let (out, _) = seeded_hi(true, 0, |_, _| {}, 0);
        assert!(out.all);
        assert!(!out.nonempty);
    }

    /// Five static layer-2 entries sourced by slots 5 to 9 (so R would be
    /// listed), all added since the last walk, with one delta slot, 3, and a
    /// control entry another can reach.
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
            ents[at + 16..at + 18].copy_from_slice(&ce::NO_RECORD.to_le_bytes());
        }
    }

    /// R seeded only by an added entry's delta slot still walks static layer
    /// 2's sources below `hi` (CR 613.1b), and an added seed lists nothing (#357).
    #[test]
    fn delta_only_seed_walks_layer2_sources_and_lists_nothing() {
        let (out, in_r) = seeded_hi(false, 16, added_layer2, 3);
        assert!(in_r && out.nonempty, "the delta slot");
        assert_eq!(out.listed, 0, "an added seed lists nothing");
        let (_, src) = seeded_hi(false, 16, added_layer2, 7);
        assert!(src, "a static layer-2 source joins R with the delta slot");
        // Sources at or past `hi` (slot 8 when hi == 8) are skipped (#356).
        let (_, past) = seeded_hi(false, 8, added_layer2, 8);
        assert!(!past, "a source at or past high() is not added to R");
        // CeRecord layer-2 entries (record != NO_RECORD) read their controller
        // from the store record, never `walk[src]`, so their source is skipped (#356).
        let (_, rec_src) = seeded_hi(
            false,
            16,
            |orders, ents| {
                added_layer2(orders, ents);
                // Turn entry 2 (src 7) into a CeRecord entry (record = 0).
                let at = CeEntry::SIZE * 2;
                ents[at + 16..at + 18].copy_from_slice(&0u16.to_le_bytes());
            },
            7,
        );
        assert!(!rec_src, "a CeRecord layer-2 source is not added to R");
    }
}
