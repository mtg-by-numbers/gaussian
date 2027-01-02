//! `repl_index`'s refresh (07 "Incremental behaviour"): the quiet test,
//! then a rebuild when it fails, in the cheapest of three forms (#393):
//!
//! - **Full** (a view never built, a rebuild owed, or the game's commander
//!   test changed): the region is zeroed and every slot below the mark and
//!   every shield row is visited.
//! - **Shields** (no slot the dirty summary or the owed set names is, or
//!   was, a source): the slot entries stay and the shield tail is written
//!   again from the kept slot-entry count.
//! - **Slots** (otherwise): the kept source-slot set is updated for the
//!   dirty and owed slots only, and the entries are written again from its
//!   set bits: O(sources + S/64), never O(S).
//!
//! All three write the same bytes (07 "Entry numbering", D17): the slot
//! entries in slot order, then the shield rows in row order. The kept
//! words sit in the top five of the 128 bucket sets, which no bucket key
//! uses (03 "Bucket keys": [`bucket::COUNT`] in use).

use super::{
    Build, Layout, NIL, ReplDef, SLOT_INPUTS, active_defs, cant_bit, class, commander,
    commander_here, counters, entry_from, entry_of, everywhere, filter, flags, given, junkyard,
    put_u16, qual, rebound, regen_def, routine, same, shield_def, skip_step, u16_at, unearth,
    yard_grant,
};
use crate::ce::part::Program;
use crate::derive::{self, DeriveError, Facts, Refresh};
use gx_state::event::emit::{chosen_source, shield_flag};
use gx_state::event::facet::{self, FacetSet};
use gx_state::event::{EventKind, bucket};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone::{self, ZoneClass, status};

/// This view's owed set (gx-state `OWED_READS`).
pub(crate) const OWED: usize = 1;

/// Bucket sets the kept words take, from the top id down: the source-slot
/// set (S bits: four E-bit sets, E = S/4), then one for the counts.
const KEPT: usize = 6;
const _: () = assert!(KEPT == gx_state::fork::REPL_KEPT);
const _: () = assert!(bucket::COUNT + KEPT <= bucket::MAX);

/// Where the source-slot set starts (bit `si`: slot `si` has entries or grants).
const fn sources_at(lay: &Layout) -> usize {
    lay.bucket(bucket::MAX - KEPT)
}

/// Where the kept yard-grant summary sits: seat mask (u8) + sig (u16).
const fn grants_at(lay: &Layout) -> usize {
    lay.bucket(bucket::MAX - 2)
}

/// Where the kept counts start: the slot-entry count (u16), the commander byte
/// (1 + the rules entries the build tested), and the `cant_kinds` byte (u8).
pub(super) const fn counts_at(lay: &Layout) -> usize {
    lay.bucket(bucket::MAX - 1)
}
// Even at the smallest layout (`n2::S = 320`, `E = 80`), one bucket set holds
// 10 bytes, leaving room for the 4 kept bytes at `counts_at`.
const _: () = assert!(gx_state::store::n2::S / 4 / 8 >= 4);

#[cfg(debug_assertions)]
mod forms {
    use core::sync::atomic::{AtomicU32, Ordering};

    pub(super) static FULL: AtomicU32 = AtomicU32::new(0);
    pub(super) static SLOTS: AtomicU32 = AtomicU32::new(0);
    pub(super) static SHIELDS: AtomicU32 = AtomicU32::new(0);

    pub(super) fn bump(c: &AtomicU32) {
        c.fetch_add(1, Ordering::Relaxed);
    }
}

/// Counts of the three rebuild forms since the last reset (`[full, slots,
/// shields]`); compiled only under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn form_counts() -> [u32; 3] {
    use core::sync::atomic::Ordering;
    [
        forms::FULL.load(Ordering::Relaxed),
        forms::SLOTS.load(Ordering::Relaxed),
        forms::SHIELDS.load(Ordering::Relaxed),
    ]
}

/// Resets [`form_counts`] to zero; compiled only under `cfg(debug_assertions)`.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn reset_form_counts() {
    use core::sync::atomic::Ordering;
    forms::FULL.store(0, Ordering::Relaxed);
    forms::SLOTS.store(0, Ordering::Relaxed);
    forms::SHIELDS.store(0, Ordering::Relaxed);
}

/// derive's refresh. Returns the slots a rebuild re-tests (S, whatever
/// its form: the count owed-set readers tell a rebuild by) or 0 for a
/// quiet refresh; a region of the wrong length is [`DeriveError::Mismatch`] (F4).
#[inline(never)]
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let s = r.facts.slots.len();
    let lay = Layout::of(r.parts.repl_index.len(), s).ok_or(DeriveError::Mismatch)?;
    let seen = derive::seen_sum(&r.parts.dr, SEEN_FACETS);
    let shields_moved = r.full || r.parts.dr.view_generation(derive::REPL_SEEN) != seen;
    let moved = !r.full && slots_moved(r, &lay);
    let n = if shields_moved || moved {
        rebuild(r, lay, moved)?;
        derive::set_view_generation(&mut r.parts.dr, derive::REPL_SEEN, seen);
        s as u32
    } else {
        0
    };
    r.parts.dr.take_slots_for(r.take_slot, OWED);
    if r.take_seat != 0 {
        for seat in 0..r.facts.n {
            r.parts.dr.take_seat(seat, r.take_seat);
        }
    }
    r.parts.dr.clear_owed(OWED);
    Ok(n)
}

/// The bits of a rebuild's word of game-wide rules entries: the game can hold a commander (903.9b).
const COMMANDERS: u8 = 1;
/// Some card of the program is an Attraction (718.6).
const ATTRACTIONS: u8 = 2;

/// Picks the rebuild's form (module doc) and runs it; `moved` is
/// [`slots_moved`].
fn rebuild(r: &mut Refresh<'_, '_, '_>, lay: Layout, moved: bool) -> Result<(), DeriveError> {
    // 903.9b is tested per slot only in a game that can hold a commander
    // (the format names one, or a seat has designated one; W5-8).
    // CR 718.6 the same, only in a game with Attractions.
    let rules = (u8::from(commander::game_has(r.facts)) * COMMANDERS)
        | (u8::from(crate::attraction::any(r.prog)) * ATTRACTIONS);
    let counts = counts_at(&lay);
    let buf = &*r.parts.repl_index;
    let kept = buf.get(counts + 2).copied();
    // Shields-only rebuild: no slot moved (granters and graveyard lands are
    // unchanged), so skip `yard_grant::collect` and keep the stored grant summary.
    if !r.full && !moved && kept == Some(1 + rules) {
        let old = live_count(buf, &lay);
        let k = usize::from(u16_at(buf, counts)).min(old);
        #[cfg(debug_assertions)]
        forms::bump(&forms::SHIELDS);
        return shields(r, lay, rules, k, old);
    }
    let copies = crate::chars::copies(r.parts.ce_orders);
    let grants = yard_grant::collect(r.prog, r.facts, (&*r.parts.chars, copies));
    if r.full || kept != Some(1 + rules) || grants.changed(buf, grants_at(&lay)) {
        #[cfg(debug_assertions)]
        forms::bump(&forms::FULL);
        return full(r, lay, rules, grants);
    }
    let old = live_count(buf, &lay);
    #[cfg(debug_assertions)]
    forms::bump(&forms::SLOTS);
    slots(r, lay, rules, old, grants)
}

/// The full form: zero the region, visit every slot below the mark.
fn full(
    r: &mut Refresh<'_, '_, '_>,
    lay: Layout,
    rules: u8,
    grants: yard_grant::YardGrants,
) -> Result<(), DeriveError> {
    let facts = r.facts;
    let s = facts.slots.len();
    let buf = &mut *r.parts.repl_index;
    buf.fill(0);
    // Every per-object head and entry link starts at NIL (0xFFFF: both bytes
    // 0xFF), filled a range at a time.
    const _: () = assert!(NIL == 0xFFFF);
    for (at, n) in [(lay.by_object(), s), (lay.next(), lay.e)] {
        if let Some(x) = buf.get_mut(at..at + 2 * n) {
            x.fill(0xFF);
        }
    }
    let ch = &*r.parts.chars;
    let copies = crate::chars::copies(r.parts.ce_orders);
    let mut b = Build {
        buf,
        lay,
        n: 0,
        kinds: 0,
        zq: 0,
        cant_kinds: 0,
        grants,
    };
    let given = given::Given::of(r.prog, (ch, r.parts.chars_spill), facts.n);
    for (si, slot) in facts.slots.iter().take(facts.slot_high).enumerate() {
        add_slot(&mut b, r.prog, facts, (ch, copies, given), rules, si, slot)?;
    }
    finish(b, r.prog, facts, rules, ch, true)
}

/// The slots form: the source-slot set takes the dirty and owed slots,
/// then every entry is written again from its set bits.
fn slots(
    r: &mut Refresh<'_, '_, '_>,
    lay: Layout,
    rules: u8,
    old: usize,
    grants: yard_grant::YardGrants,
) -> Result<(), DeriveError> {
    let facts = r.facts;
    let prog = r.prog;
    let parts = &mut *r.parts;
    let copies = crate::chars::copies(parts.ce_orders);
    let (dr, buf, ch) = (&parts.dr, &mut *parts.repl_index, &*parts.chars);
    let given = given::Given::of(prog, (ch, parts.chars_spill), facts.n);
    let src = sources_at(&lay);
    let bytes = facts.slots.len() / 8;
    // The old sources' heads go back to NIL: each is written again below.
    let mut was = Ones::new(buf, src, bytes);
    while let Some(si) = was.next_in(buf) {
        put_u16(buf, lay.by_object() + 2 * si, NIL);
    }
    derive::any_owed(dr, SLOT_INPUTS, OWED, |si| {
        let on = facts.slots.get(si).is_some_and(|sl| {
            has_entries(prog, facts, (ch, copies), rules, grants.mask(), si, sl)
                || given::here(given, sl, si)
        });
        put_bit(buf, src, si, on);
        false
    });
    clear(buf, &lay, 0, old);
    let mut b = Build {
        buf,
        lay,
        n: 0,
        kinds: 0,
        zq: 0,
        cant_kinds: 0,
        grants,
    };
    let mut at = Ones::new(b.buf, src, bytes);
    while let Some(si) = at.next_in(b.buf) {
        if let Some(slot) = facts.slots.get(si) {
            add_slot(&mut b, prog, facts, (ch, copies, given), rules, si, slot)?;
        }
    }
    finish(b, prog, facts, rules, ch, true)
}

/// The shields form: entries from `k` (the slot-entry count) are written
/// again; the slot entries, their kinds and their zone-move classes stay.
fn shields(
    r: &mut Refresh<'_, '_, '_>,
    lay: Layout,
    rules: u8,
    k: usize,
    old: usize,
) -> Result<(), DeriveError> {
    let ch = &*r.parts.chars;
    let buf = &mut *r.parts.repl_index;
    clear(buf, &lay, k, old);
    let mut kinds = 0u128;
    let mut cant_kinds = 0u8;
    for i in 0..k {
        if let Some(e) = buf
            .get(ReplEntry::SIZE * i..ReplEntry::SIZE * (i + 1))
            .map(entry_from)
            && let Some(kind) = EventKind::from_u8(e.kind)
        {
            kinds |= kind.mask();
            if e.class() == class::CANT {
                cant_kinds |= cant_bit(kind);
            }
        }
    }
    // Recompute the slot entries' zone-move classes from their kept buckets
    // (a regeneration shield adds a zone-move class in `finish`).
    let mut zq = 0u16;
    if kinds & EventKind::ZoneMove.mask() != 0 {
        let bytes = lay.set_bytes();
        for c in 0..ZoneClass::COUNT as u8 {
            let cl = ZoneClass::from_u8(c).unwrap_or(ZoneClass::Other);
            let at = lay.bucket(bucket::id(EventKind::ZoneMove, cl) as usize);
            if buf
                .get(at..at + bytes)
                .is_some_and(|s| s.iter().any(|&b| b != 0))
            {
                zq |= 1 << c;
            }
        }
    }
    let b = Build {
        buf,
        lay,
        n: k,
        kinds,
        zq,
        cant_kinds,
        grants: yard_grant::YardGrants::EMPTY,
    };
    finish(b, r.prog, r.facts, rules, ch, false)
}

/// Per-refresh program flags hoisted out of the per-slot quiet walk.
#[derive(Clone, Copy)]
struct ReplFlags {
    has_repl: bool,
    has_grants: bool,
    has_skip: bool,
    attractions: bool,
    bf: u8,
    stack: u8,
}

impl ReplFlags {
    #[inline]
    fn of(prog: &dyn Program, n: usize) -> Self {
        Self {
            has_repl: prog.has_repl_defs(),
            has_grants: prog.has_yard_grants(),
            has_skip: skip_step::enabled(prog),
            attractions: crate::attraction::any(prog),
            bf: zone::battlefield(n),
            stack: zone::stack(n),
        }
    }
}

/// Whether a slot with a dirty input or owed to the view (another view
/// took its bit, or `chars` flipped its abilities) was a source at the last
/// build (its per-object head is set) or is one now. With no such slot and
/// no shield row moved since ([`derive::REPL_SEEN`]) the refresh is quiet:
/// a rebuild would write the bytes the index holds (07 "Data").
fn slots_moved(r: &Refresh<'_, '_, '_>, lay: &Layout) -> bool {
    let (buf, ch, f) = (&*r.parts.repl_index, &*r.parts.chars, r.facts);
    let copies = crate::chars::copies(r.parts.ce_orders);
    let prev_mask = buf.get(grants_at(lay)).copied().unwrap_or(0);
    let src = sources_at(lay);
    let rf = ReplFlags::of(r.prog, f.n);
    let given = given::Given::of(r.prog, (ch, r.parts.chars_spill), f.n);
    let by_obj = buf
        .get(lay.by_object()..lay.by_object() + 2 * f.slots.len())
        .unwrap_or(&[])
        .as_chunks::<2>()
        .0;
    derive::any_owed(&r.parts.dr, SLOT_INPUTS, OWED, |si| {
        match by_obj.get(si).map_or(NIL, |b| u16::from_le_bytes(*b)) {
            NIL => {
                bit_at(buf, src, si)
                    || lists_fast(r.prog, f, (ch, copies), prev_mask, rf, si)
                    || f.slots.get(si).is_some_and(|sl| given::here(given, sl, si))
            }
            // A source stays quiet when a rebuild would write its entries again.
            head => {
                let kept = (prev_mask, rf.attractions, given);
                !same::entries_kept(r.prog, f, (buf, lay), (ch, copies), kept, si, head)
            }
        }
    })
}

/// Whether a visible battlefield permanent in `slot` has any printed/piled
/// replacement definition or yard-grant definition.
#[inline(always)]
fn lists_bf_defs(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (ch, copies): (&[u8], bool),
    rf: ReplFlags,
    si: usize,
    slot: &Slot,
) -> bool {
    let want =
        |d: &ReplDef| everywhere::on_battlefield(d) || (rf.has_grants && yard_grant::is_grant(d));
    if !copies && crate::ce::part::copy_val::patch(slot.base) == 0 {
        if !rf.has_repl && !rf.has_grants && !rf.has_skip && slot.card < super::stub::FIRST {
            return false;
        }
        if slot.face & crate::ce::part::copy_val::PROFILE != 0 {
            return false;
        }
        let face = crate::chars::printed_face(prog, slot.card, slot.face);
        return active_defs(prog, slot.ctl_base, (slot.card, face))
            .iter()
            .any(want)
            || (rf.has_skip && skip_step::has_def(prog, slot.card, face));
    }
    piled_defs(prog, (copies, facts.patches), slot, ch, si).any(want)
        || (rf.has_skip && skip_step::has_piled(prog, (copies, facts.patches), slot, ch, si))
}

/// Fast path for [`lists`] with per-refresh flags hoisted and battlefield
/// slots tested first.
#[inline]
fn lists_fast(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (ch, copies): (&[u8], bool),
    grant_mask: u8,
    rf: ReplFlags,
    si: usize,
) -> bool {
    let Some(slot) = facts.slots.get(si) else {
        return false;
    };
    if commander_here(slot, facts.n) || (rf.attractions && junkyard::here(prog, slot, facts.n)) {
        return true;
    }
    if slot.zone == rf.bf {
        if slot.status & status::PHASED_OUT == 0 && counters::kinds_of(facts, slot) != 0 {
            return true;
        }
        if facts
            .slot_facts
            .get(si)
            .is_some_and(|w| gx_state::facts::get(*w, gx_state::facts::UNEARTHED) != 0)
        {
            return true;
        }
        // One that is not visible can still be the source of a definition that works
        // everywhere ([`everywhere::lists`]), as the rebuild lists it.
        if slot.status & (status::PHASED_OUT | status::FACE_DOWN) == 0
            && crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL == 0
        {
            return lists_bf_defs(prog, facts, (ch, copies), rf, si, slot);
        }
    }
    lists_off_bf(prog, facts, (ch, copies), grant_mask, rf, si, slot)
}

#[cold]
#[inline(never)]
fn lists_off_bf(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (ch, copies): (&[u8], bool),
    grant_mask: u8,
    rf: ReplFlags,
    si: usize,
    slot: &Slot,
) -> bool {
    (slot.zone == rf.stack && rebound::here(prog, facts, slot, si))
        || (rf.has_grants && yard_grant::has_grant_def(prog, facts, (ch, copies), si, slot))
        || if visible(prog, facts, ch, si, slot) {
            piled_defs(prog, (copies, facts.patches), slot, ch, si).any(everywhere::on_battlefield)
                || (rf.has_skip
                    && skip_step::has_piled(prog, (copies, facts.patches), slot, ch, si))
        } else {
            everywhere::lists((prog, rf.has_repl), copies, slot, ch, si)
                || (grant_mask != 0 && yard_grant::lists_yard(grant_mask, ch, si, slot))
                || (rf.has_skip
                    && skip_step::outlives_source()
                    && slot.zone != zone::NONE
                    && skip_step::has_piled(prog, (copies, facts.patches), slot, ch, si))
        }
}

/// The replacement definitions of slot `si`, resolved through
/// [`crate::chars::ability_face`] (handles copies, prototypes, and `PROFILE`).
#[inline]
pub(super) fn slot_defs<'p>(
    prog: &'p dyn Program,
    copies: bool,
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> &'p [ReplDef] {
    crate::chars::ability_face(prog, copies, slot, ch, si)
        .map_or(&[], |at| active_defs(prog, slot.ctl_base, at))
}

/// The replacement definitions of the permanent in slot `si`: [`slot_defs`] of
/// its face, then of each component under the top of a merged one (CR 702.140e).
#[inline]
pub(super) fn piled_defs<'p>(
    prog: &'p dyn Program,
    (copies, patches): (bool, &'p [gx_state::store::d11_copy_faces::Patch]),
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> impl Iterator<Item = &'p ReplDef> + Clone + use<'p> {
    placed_defs(prog, (copies, patches), slot, ch, si).map(|(_, def)| def)
}

/// [`piled_defs`], each with the component it is of, 0 for the top: what an entry keeps
/// ([`ReplEntry::reserve`]), so that its rows are read on the card that has it.
#[inline]
pub(super) fn placed_defs<'p>(
    prog: &'p dyn Program,
    (copies, patches): (bool, &'p [gx_state::store::d11_copy_faces::Patch]),
    slot: &Slot,
    ch: &[u8],
    si: usize,
) -> impl Iterator<Item = (u8, &'p ReplDef)> + Clone + use<'p> {
    let ctl_base = slot.ctl_base;
    crate::chars::ability_faces(prog, (copies, patches), slot, ch, si)
        .zip(0u8..)
        .flat_map(move |(at, nth)| {
            active_defs(prog, ctl_base, at)
                .iter()
                .map(move |def| (nth, def))
        })
}

/// Whether slot `si` offers its own entries: functions in its zone (on the
/// battlefield, or an emblem in the command zone; CR 114.4), not phased out
/// or face down, not stripped of its abilities in layer 6 (CR 613.1f, 614.4).
pub(super) fn visible(
    prog: &dyn Program,
    facts: &Facts<'_>,
    ch: &[u8],
    si: usize,
    slot: &Slot,
) -> bool {
    crate::emblem::functions(slot, prog, facts.n)
        && slot.status & (status::PHASED_OUT | status::FACE_DOWN) == 0
        && crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL == 0
}

/// Whether a rebuild writes an entry for slot `si`.
fn has_entries(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (ch, copies): (&[u8], bool),
    rules: u8,
    grant_mask: u8,
    si: usize,
    slot: &Slot,
) -> bool {
    (rules & COMMANDERS != 0 && commander_here(slot, facts.n))
        || (rules & ATTRACTIONS != 0 && junkyard::here(prog, slot, facts.n))
        || counters::lists(facts, slot)
        || unearth::unearth_here(facts, slot, si)
        || rebound::here(prog, facts, slot, si)
        || yard_grant::has_grant_def(prog, facts, (ch, copies), si, slot)
        || if visible(prog, facts, ch, si, slot) {
            piled_defs(prog, (copies, facts.patches), slot, ch, si).any(everywhere::on_battlefield)
                || (skip_step::enabled(prog)
                    && skip_step::has_piled(prog, (copies, facts.patches), slot, ch, si))
        } else {
            everywhere::lists((prog, prog.has_repl_defs()), copies, slot, ch, si)
                || yard_grant::lists_yard(grant_mask, ch, si, slot)
                || (skip_step::enabled(prog)
                    && skip_step::outlives_source()
                    && slot.zone != zone::NONE
                    && skip_step::has_piled(prog, (copies, facts.patches), slot, ch, si))
        }
}

/// Adds slot `si`'s entries and those it was given, then its counter rules entries (122.1c,
/// 122.1h), its 903.9b and unearth rules entries, and keeps its source bit.
fn add_slot(
    b: &mut Build<'_>,
    prog: &dyn Program,
    facts: &Facts<'_>,
    (ch, copies, given): (&[u8], bool, Option<given::Given<'_>>),
    rules: u8,
    si: usize,
    slot: &Slot,
) -> Result<(), DeriveError> {
    let (first, mut granter) = (b.n, false);
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    if visible(prog, facts, ch, si, slot) {
        for (nth, def) in placed_defs(prog, (copies, facts.patches), slot, ch, si) {
            if yard_grant::is_grant(def) {
                granter = true;
            } else if everywhere::on_battlefield(def) {
                known(prog, def);
                b.add(
                    &super::of_component(entry_of(def, src, NIL), nth),
                    def.zq,
                    Some(si),
                )?;
            }
        }
        skip_step::add(b, prog, (copies, facts.patches), (slot, ch, si, src), true)?;
    } else {
        // CR 113.6, 702.52a: definitions that function outside the battlefield.
        for def in everywhere::defs_of(prog, copies, slot, ch, si) {
            if everywhere::active_off_bf(def, slot) {
                known(prog, def);
                b.add(&entry_of(def, src, NIL), def.zq, Some(si))?;
            }
        }
        if let Some(def) = yard_grant::def_for(&b.grants, ch, si, slot) {
            known(prog, &def);
            b.add(&entry_of(&def, src, NIL), def.zq, Some(si))?;
        }
        skip_step::add(b, prog, (copies, facts.patches), (slot, ch, si, src), false)?;
        granter = yard_grant::has_grant_def(prog, facts, (ch, copies), si, slot);
    }
    given::add(b, given, (slot, si, src))?;
    counters::add(b, facts, slot, si)?;
    if rules & COMMANDERS != 0 && commander_here(slot, facts.n) {
        commander::add(b, slot, si, facts.n)?;
    }
    if rules & ATTRACTIONS != 0 && junkyard::here(prog, slot, facts.n) {
        junkyard::add(b, slot, si)?;
    }
    if unearth::unearth_here(facts, slot, si) {
        unearth::add(b, slot, si)?;
    }
    if rebound::here(prog, facts, slot, si) {
        rebound::add(b, (prog, facts), slot, si)?;
    }
    put_bit(b.buf, sources_at(&b.lay), si, b.n > first || granter);
    Ok(())
}

/// A program that says no move can be forbidden (`Program::has_cant_move`)
/// serves no definition that forbids one, printed, granted, created or a stub:
/// a cost would no longer ask about it (CR 614.17b). The same for `Program::has_cant_enter` and a land play.
#[inline]
fn known(prog: &dyn Program, def: &ReplDef) {
    debug_assert!(!def.cant_move() || prog.has_cant_move(), "{def:?}");
    debug_assert!(!def.cant_enter() || prog.has_cant_enter(), "{def:?}");
    let whole = def.qualifier == gx_prog::repl::qual::DRAWS;
    debug_assert!(!whole || prog.has_whole_draws(), "{def:?}");
}

/// The replacement definition for one live shield row, or `None` when inert.
#[inline]
fn shield_def_of(
    prog: &dyn Program,
    sh: &gx_state::store::d07_replacement::Shield,
) -> Option<ReplDef> {
    if sh.flags & shield_flag::BODY == 0 && sh.remaining == 0 {
        return None;
    }
    if sh.flags & shield_flag::REGENERATION != 0 {
        return Some(regen_def());
    }
    if sh.flags & shield_flag::BODY != 0 {
        return prog
            .has_repl_routines()
            .then(|| prog.repl_routine_at(sh.rider, sh.source_filter))
            .flatten();
    }
    if super::permanent::is_damage_to(sh.rider) {
        return Some(super::permanent::shield_redirect(sh));
    }
    if routine::form(sh.rider) == routine::SHIELD_GAIN {
        return Some(super::permanent::shield_then(sh));
    }
    if let Some(step) = skip_step::shield_step(sh.rider) {
        return Some(skip_step::shield_def(step));
    }
    Some(shield_def(sh.source_filter))
}

/// Whether the live shield row `sh` prevents damage (CR 615.1a), rather than
/// redirects it (CR 614.9), regenerates (CR 701.19a) or replaces another event.
pub fn shield_prevents(prog: &dyn Program, sh: &gx_state::store::d07_replacement::Shield) -> bool {
    shield_def_of(prog, sh).is_some_and(|def| {
        matches!(
            routine::form(def.routine),
            routine::SHIELD | routine::SHIELD_GAIN
        )
    })
}

/// Whether the live shield row `sh` says where the one spell that it keeps goes as it resolves (CR 608.2n).
pub fn body_resolves(prog: &dyn Program, sh: &gx_state::store::d07_replacement::Shield) -> bool {
    sh.flags & shield_flag::BODY != 0
        && sh.flags & shield_flag::KEPT_FOR_TEXT == 0
        && shield_def_of(prog, sh).is_some_and(|def| {
            def.kind == EventKind::ZoneMove
                && def.qualifier == super::qual::RESOLVED
                && def.affected == super::filter::SELF
        })
}

/// The damage source the text of the live body row `sh` names ([`chosen_source`], CR 609.7a); `None` for a row whose text names none.
pub fn body_source(
    prog: &dyn Program,
    sh: &gx_state::store::d07_replacement::Shield,
) -> Option<u32> {
    let def = (sh.flags & shield_flag::BODY != 0)
        .then(|| shield_def_of(prog, sh))
        .flatten()?;
    (def.source == super::filter::SHIELD_SOURCE).then(|| chosen_source(sh))
}

/// The routine of the text that the live body row `sh` has followed ([`act::RUN`]); `None` for a row without one.
pub fn body_text(prog: &dyn Program, sh: &gx_state::store::d07_replacement::Shield) -> Option<u16> {
    use gx_prog::repl::body::{act, row, shield_row};
    let def = (sh.flags & shield_flag::BODY != 0)
        .then(|| shield_def_of(prog, sh))
        .flatten()?;
    let b = prog.repl_body(row(def.routine).or_else(|| shield_row(def.routine))?)?;
    b.steps.iter().find(|s| s.act == act::RUN).map(|s| s.what)
}

/// Adds the live shield rows in row order (CR 615.7), then writes the kind
/// mask, the zone-move classes and the kept counts.
fn finish(
    mut b: Build<'_>,
    prog: &dyn Program,
    facts: &Facts<'_>,
    rules: u8,
    ch: &[u8],
    write_grants: bool,
) -> Result<(), DeriveError> {
    let k = b.n;
    for (w, &free) in facts.shields_free.iter().enumerate() {
        let mut live = !free;
        while live != 0 {
            let row = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            let Some(sh) = facts.shields.get(row) else {
                break;
            };
            if let Some(def) = shield_def_of(prog, sh) {
                known(prog, &def);
                b.add(&entry_of(&def, sh.recipient, row as u16), def.zq, None)?;
            }
        }
    }
    let all = b.n;
    let (lay, kinds, zq, cant_kinds, grants) = (b.lay, b.kinds, b.zq, b.cant_kinds, b.grants);
    let buf = b.buf;
    if let Some(x) = buf.get_mut(lay.kinds()..lay.kinds() + 16) {
        x.copy_from_slice(&kinds.to_le_bytes());
    }
    put_u16(buf, lay.zq(), zq);
    let mask = if kinds & EventKind::SeatLeaves.mask() != 0 {
        cant_lose_mask(buf, lay, facts, ch, all)
    } else {
        0
    };
    if let Some(x) = buf.get_mut(lay.cant_lose()) {
        *x = mask;
    }
    if write_grants {
        grants.write(buf, grants_at(&lay));
    }
    let counts = counts_at(&lay);
    put_u16(buf, counts, k as u16);
    if let Some(x) = buf.get_mut(counts + 2) {
        *x = 1 + rules;
    }
    if let Some(x) = buf.get_mut(counts + 3) {
        *x = cant_kinds;
    }
    Ok(())
}

/// Whether entry `e` drops a `SeatLeaves` loss: kind `SeatLeaves`, class
/// `CANT`, `DROP 0`, no optional, source `ANY`, qualifier `ANY` or `LOST`.
/// Any other shape sets no mask bit (the mask may never be larger than what
/// the probe would drop).
fn loss_drop(e: &ReplEntry) -> bool {
    e.kind == EventKind::SeatLeaves as u8
        && e.class() == class::CANT
        && e.routine == routine::code(routine::DROP, 0)
        && e.flags() & flags::OPTIONAL == 0
        && e.source_filter == filter::ANY
        && matches!(e.qualifier, qual::ANY | qual::LOST)
}

/// The controller of entry `e`'s source, resolved as `gx-core::replace`
/// resolves a filter's "you" (CR 108.4, 613.1b): the layer-2 controller on
/// the battlefield, the stack controller on the stack, the owner elsewhere.
fn entry_controller(facts: &Facts<'_>, ch: &[u8], source: u32) -> Option<u8> {
    let r = ObjRef::from_u32(source);
    let si = usize::from(r.slot);
    let slot = facts
        .slots
        .get(si)
        .filter(|s| s.incarnation == r.incarnation)?;
    Some(if slot.zone == zone::battlefield(facts.n) {
        if si < facts.slots.len() {
            crate::chars::entry_at(ch, si).controller()
        } else {
            slot.controller()
        }
    } else if slot.zone == zone::stack(facts.n) {
        slot.controller()
    } else {
        slot.owner()
    })
}

/// The can't-lose mask over entries `0..n` (the live slot entries, then the shield rows): bit `k`
/// set when an entry drops a `SeatLeaves` loss for seat `k` (CR 104.3a).
/// The affected filter `ANY` names every seat, `YOU` the source's
/// controller, or the seat that an effect's row names (CR 611.2a), `OPPONENT` every other seat.
fn cant_lose_mask(buf: &[u8], lay: Layout, facts: &Facts<'_>, ch: &[u8], n: usize) -> u8 {
    let seats = facts.n;
    let all = if seats >= 8 { 0xFF } else { (1u8 << seats) - 1 };
    let mut mask = 0u8;
    for i in 0..n.min(lay.e) {
        let at = ReplEntry::SIZE * i;
        let Some(e) = buf.get(at..at + ReplEntry::SIZE).map(entry_from) else {
            break;
        };
        if !loss_drop(&e) {
            continue;
        }
        let seat = u8::try_from(e.source).ok();
        let Some(controller) = seat.or_else(|| entry_controller(facts, ch, e.source)) else {
            continue;
        };
        mask |= match e.affected_filter {
            filter::ANY => all,
            filter::YOU => 1u8 << controller,
            filter::OPPONENT => all & !(1u8 << controller),
            _ => 0,
        };
    }
    mask
}

/// The kind of entry `i`.
fn kind_at(buf: &[u8], i: usize) -> Option<EventKind> {
    let e = buf
        .get(ReplEntry::SIZE * i..ReplEntry::SIZE * (i + 1))
        .map(entry_from)?;
    EventKind::from_u8(e.kind)
}

/// Entries in the live set (`0..n`: the set is a prefix).
fn live_count(buf: &[u8], lay: &Layout) -> usize {
    buf.get(lay.live()..lay.live() + lay.set_bytes())
        .map_or(0, |x| x.iter().map(|b| b.count_ones() as usize).sum())
}

/// Removes entries `from..to`: their bucket bits (by their kind; a
/// zone-move entry's from every class), live bits, links and bytes.
fn clear(buf: &mut [u8], lay: &Layout, from: usize, to: usize) {
    for i in from..to {
        match kind_at(buf, i) {
            Some(kind @ EventKind::ZoneMove) => {
                for c in 0..ZoneClass::COUNT as u8 {
                    let cl = ZoneClass::from_u8(c).unwrap_or(ZoneClass::Other);
                    put_bit(buf, lay.bucket(bucket::id(kind, cl) as usize), i, false);
                }
            }
            Some(kind) => {
                let b = bucket::id(kind, ZoneClass::Enter);
                if b != bucket::NONE {
                    put_bit(buf, lay.bucket(b as usize), i, false);
                }
            }
            None => {}
        }
        put_bit(buf, lay.live(), i, false);
        put_u16(buf, lay.next() + 2 * i, NIL);
        if let Some(x) = buf.get_mut(ReplEntry::SIZE * i..ReplEntry::SIZE * (i + 1)) {
            x.fill(0);
        }
    }
}

fn bit_at(buf: &[u8], at: usize, i: usize) -> bool {
    buf.get(at + i / 8)
        .is_some_and(|&x| x & (1 << (i % 8)) != 0)
}

/// Sets or clears bit `i` of the set at byte `at`.
fn put_bit(buf: &mut [u8], at: usize, i: usize, on: bool) {
    if let Some(x) = buf.get_mut(at + i / 8) {
        if on {
            *x |= 1 << (i % 8);
        } else {
            *x &= !(1 << (i % 8));
        }
    }
}

/// The set bits of a byte set, ascending, a 64-bit word at a time; the
/// words are read from the buffer handed to each step, so a caller may
/// write the buffer between steps (bits already passed are not read again).
struct Ones {
    at: usize,
    bytes: usize,
    word: usize,
    m: u64,
}

impl Ones {
    fn new(buf: &[u8], at: usize, bytes: usize) -> Self {
        let mut o = Self {
            at,
            bytes,
            word: 0,
            m: 0,
        };
        o.m = o.load(buf);
        o
    }
    fn load(&self, buf: &[u8]) -> u64 {
        let lo = 8 * self.word;
        let mut w = [0u8; 8];
        for (j, x) in w.iter_mut().enumerate() {
            if lo + j < self.bytes {
                *x = buf.get(self.at + lo + j).copied().unwrap_or(0);
            }
        }
        u64::from_le_bytes(w)
    }
    fn next_in(&mut self, buf: &[u8]) -> Option<usize> {
        while self.m == 0 {
            self.word += 1;
            if 8 * self.word >= self.bytes {
                return None;
            }
            self.m = self.load(buf);
        }
        let b = self.m.trailing_zeros() as usize;
        self.m &= self.m - 1;
        Some(64 * self.word + b)
    }
}

/// The store-wide input [`derive::REPL_SEEN`] sums: the shield rows. The
/// effect set (`CE`, a stamp-only input) is in every zone move's write-set
/// and changes no entry the rebuild writes, so it is not summed.
const SEEN_FACETS: FacetSet = facet::SHIELDS;

/// Whether face `face` of card `card` has a static ability with a layer-1a
/// `Op::Copy` part (so a newly entering static cloner invalidates `may_hear`
/// even when `ce::head::special::COPY` was not yet set).
#[inline]
fn has_copy_static(prog: &dyn Program, card: u16, face: u8) -> bool {
    let statics = prog.statics(card, face);
    !statics.is_empty()
        && statics.iter().any(|st| {
            (0..st.parts).any(|p| {
                crate::ce::part_of(prog, st.routine, p)
                    .is_some_and(|part| part.op == crate::ce::part::Op::Copy)
            })
        })
}

/// The kinds a read of the index could show without a refresh (a superset;
/// 03 "No listener"), or `None` when only a refresh can tell: the index was
/// built, no shield row or `CeRecord` moved since, no unconsumed `ce` change
/// or stale `RemoveAll`/`Copy` CE is pending, and no slot the dirty summary or
/// the owed set names is now a source (a commander outside the command zone,
/// an unearthed battlefield permanent, a battlefield permanent with a shield
/// or a finality counter, or a battlefield card / command-zone
/// emblem with a replacement definition or static `Op::Copy`). The last
/// build's kind mask then holds every entry a refresh would write. Costs a
/// walk over the dirty summary, nothing on a fresh index, and pulls nothing.
pub fn may_hear<G, D>(g: &G, d: &mut D, prog: &dyn Program) -> Option<u128>
where
    G: derive::Source + ?Sized,
    D: derive::Buffer + ?Sized,
{
    if derive::fresh_by_mask(&*d, super::ID) {
        return super::read(&*d).ok().map(|r| r.kinds());
    }
    let parts = d.parts();
    let dr = &parts.dr;
    let special = crate::ce::special(parts.ce_orders);
    let sensitive = crate::ce::head::special::REMOVE_ALL | crate::ce::head::special::COPY;
    if dr.view_generation(super::ID as usize) == 0
        || dr.view_generation(derive::REPL_SEEN) != derive::seen_sum(dr, SEEN_FACETS)
        || dr.view_generation(derive::CE_RECORDS) != dr.view_generation(derive::CE_SEEN)
        || crate::ce::changed(parts.ce_orders)
        || (special & sensitive != 0
            && (!derive::is_fresh(dr, derive::ViewId::Ce)
                || !derive::is_fresh(dr, derive::ViewId::Chars)))
    {
        return None;
    }
    // A grant is known once the layers are walked; the pull tells then.
    if prog.gives_replacement() {
        return None;
    }
    let copies = special & crate::ce::head::special::COPY != 0;
    let prev_mask = if prog.has_yard_grants() {
        Layout::of(parts.repl_index.len(), parts.dr.s)
            .and_then(|lay| parts.repl_index.get(grants_at(&lay)).copied())
            .unwrap_or(0)
    } else {
        0
    };
    let has_skip = skip_step::enabled(prog);
    let attractions = crate::attraction::any(prog);
    let mut facts = None;
    let bf = zone::battlefield(parts.n);
    let new = derive::owed_within(dr, SLOT_INPUTS, OWED, |si| {
        let (f, served) = facts.get_or_insert_with(|| (g.facts(), prog.has_repl_defs()));
        slot_may_hear(
            prog,
            f,
            parts.chars,
            (copies, *served, has_skip, attractions),
            (bf, prev_mask),
            si,
        )
    });
    // Defer `read` (layout validation) until the index is actually usable.
    (new == Some(false))
        .then(|| super::read(&*d).ok().map(|r| r.kinds()))
        .flatten()
}

/// Per-slot invalidation check for [`may_hear`].
fn slot_may_hear(
    prog: &dyn Program,
    f: &Facts<'_>,
    ch: &[u8],
    (copies, served, has_skip, attractions): (bool, bool, bool, bool),
    (bf, prev_mask): (u8, u8),
    si: usize,
) -> bool {
    let Some(s) = f.slots.get(si) else {
        return false;
    };
    if commander_here(s, f.n)
        || rebound::here(prog, f, s, si)
        || (attractions && junkyard::here(prog, s, f.n))
    {
        return true;
    }
    if s.zone == bf {
        if counters::lists(f, s) || unearth::unearth_here(f, s, si) {
            return true;
        }
    } else if !crate::emblem::commands(s, prog, f.n) {
        return everywhere::lists((prog, served), copies, s, ch, si)
            || (prev_mask != 0 && yard_grant::in_granted_yard(prev_mask, s))
            || (yard_grant::outlives_source()
                && yard_grant::has_grant_def(prog, f, (ch, copies), si, s))
            || skip_step::may_hear_off_bf(prog, has_skip, s);
    }
    crate::chars::ability_faces(prog, (copies, f.patches), s, ch, si).any(|(card, face)| {
        !super::defs(prog, card, face).is_empty()
            || (has_skip && skip_step::has_def(prog, card, face))
            || has_copy_static(prog, card, face)
    })
}
