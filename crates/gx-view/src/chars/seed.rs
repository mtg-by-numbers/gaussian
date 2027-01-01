//! Seeding R, the slots a `chars` refresh walks (06 "Incremental behaviour"):
//! from the dirty summary, widened to every slot an entry can reach by a moved
//! "you" and by a live removal of abilities (CR 613.1f), or to the battlefield and the counting sources by a
//! counted size (CR 604.3).

use super::patch::STATUS_ONLY;
use super::{CeEntry, Op, RLIST, SLOT_INPUTS, ce, flag, layer};
use crate::ce::part::Part;
use crate::derive::{self, Facts, Program, Refresh};
use gx_state::event::emit::ce_scope;
use gx_state::zone;

mod history;
mod reached;
mod unread;
use reached::reached;
pub(crate) use unread::record_reads;
pub(crate) use unread::{ALWAYS, unread};
pub use unread::{WIDE, board_reads_hand_or_stack, board_reads_zone, hand_stack_writes};

/// Whether an affected object of a `ce` scope that is not a filter has a
/// dirty input: a locked set's members (611.2c; a set id is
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

/// `SPECIAL` header bits that widen R to every slot an entry can reach
/// ([`Reach::Reached`]): a live removal of abilities (CR 613.1f), and a
/// layer-4, layer-5, layer-6 keyword or layer-7 dependency pair (CR 613.8a:
/// the trial must see every object a provider reaches, not only dirty slots).
/// A full-walk entry ([`ce::head::special::FULL_WALK_ANY`]) widens it to the
/// battlefield and its own source ([`Reach::Battlefield`]).
const WIDEN_REACHED: u32 = ce::head::special::REMOVE_ALL
    | ce::head::special::TYPES_REACHED
    | ce::head::special::COLOUR_REACHED
    | ce::head::special::PT_REACHED
    | ce::head::special::ABILITY_REACHED;

/// Every `SPECIAL` bit that may widen R when something moved ([`widen`]). A board with
/// none of them never asks whether a count moved ([`unread::counts_moved`]).
pub(crate) const WIDEN: u32 =
    WIDEN_REACHED | ce::head::special::FULL_WALK_ANY | ce::head::special::CONTROL_REACHED;

/// Slot facets a counted size or a full-walk static condition reads (CR
/// 604.3, 611.3a): zone, characteristics, statics, control, phasing,
/// designations (commanders), counters and stickers. The status-only patch facets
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
    | gx_state::event::facet::COUNTERS
    | gx_state::event::facet::STICKERS
    | gx_state::event::facet::PILE;
const _: () = assert!(COUNT_READS & STATUS_ONLY == 0);

/// What the entries' reach can add to R, on top of the dirty slots.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// Nothing: R is the dirty slots and the added entries' reach.
    None,
    /// The battlefield segment and every full-walk entry's source: what a
    /// counted size reads (CR 604.3, 613.4a).
    Battlefield,
    /// Every slot some live entry can reach, and every entry's source: the
    /// battlefield segment, the graveyards and the stack where a scope names one of
    /// them (CR 611.3a), each entry's source and its attached object, and each
    /// locked set's members and named object (611.2c). What a live removal
    /// of abilities can change (CR 613.1f, 613.6) and what a dependency
    /// pair's trial reads (613.8a; [`reached()`]).
    Reached,
    /// The slots of [`Reach::Reached`], whichever slot is dirty: the entries
    /// themselves moved, or the "you" one of them reads (CR 611.3a, 613.1b).
    Moved,
    /// Every slot: only a refresh with no old entries to compare with.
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
            // source or affected object widens R to what entries reach (F18).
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
        let mut m = dr.chars_summary_word(k) & rw;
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
/// (06 "Incremental behaviour"). It is never [`Reach::All`]: that is for a
/// refresh with no old entries to compare with.
///
/// A wide change of the entries, a layer-2 control change near a dirty object,
/// and a dirty source whose controller moved widen it to [`Reach::Moved`], a
/// removal of abilities and a dependency pair to [`Reach::Reached`]. An entry that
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
    // A control effect or a source whose "you" moved change objects that are
    // neither dirty nor in the delta set, but only ones an entry reaches
    // ([`widen_wide`]).
    let moved = if special & ce::head::special::CONTROL_ENTRY != 0 {
        widen_control(r, s)
    } else {
        widen_reach(r, s)
    };
    if moved {
        return Reach::Moved;
    }
    // A live removal of abilities (CR 613.1f) can change which statics are
    // present (613.6) at any source it reaches, and so any object those
    // statics reach; a dependency pair (613.8a) is ordered by a trial over
    // every object its provider reaches. Both are inside the slots an entry
    // can reach, so R is those ([`reached`]), never the libraries.
    if special & WIDEN_REACHED != 0 {
        return Reach::Reached;
    }
    // A dependency among layer-2 control entries (CR 613.8a) is decided by
    // whether one entry moves any battlefield object into another's set, so a
    // walk that sees only the dirty objects can order the pair differently
    // from a full walk: R holds the battlefield (#1622).
    if special & WIDEN != 0 {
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
        // Engine point (CR 110.2b): wrong, a permanent's layer-0 controller
        // is its owner.
        0 if gx_state::mutant::LIVE && gx_state::mutant::on("controller-seeds-from-owner") => {
            slot.owner()
        }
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

/// Slots of the status-only patch a seed can hold. A status-only slot past
/// it is walked instead, which writes the same entry at the cost of a layer
/// walk: an untap step over a full board overflowed eight.
const PATCHES: usize = 24;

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

/// Puts the source of every static layer-2 entry in R ([`widened`], W6-2).
/// Skips `CeRecord` entries (their controller comes from the store record,
/// never `walk[src]`) and sources at or past `hi`.
fn layer2_sources(ents: &[u8], orders: &[u8], set: &mut [u32], hi: usize) {
    for i in 0..ce::count_raw(orders) {
        let l = ce::layer_at(ents, i);
        if l > layer::L2 {
            break;
        }
        if l < layer::L2 || ce::record_at(ents, i) != ce::NO_RECORD {
            continue;
        }
        let src = ce::src_at(ents, i) as u16 as usize;
        if src < hi {
            derive::put(set, src, true);
        }
    }
}

/// Clears `set` once on the first non-status-only dirty slot; cold so
/// `dirty_reach`'s hot loop stays free of inline `memset` spills.
#[cold]
#[inline(never)]
fn clear_set(set: &mut [u32]) {
    set.fill(0);
}

/// Fills R from the `chars` dirty summary (03 "Incremental behaviour"): only
/// the slots it names can hold a dirty input, a word of 64 at a time. It is
/// the slots whose mask may hold a [`SLOT_INPUTS`] facet, not the shared
/// summary, which a stale view keeps a slot in long after `chars` read its
/// bits. A slot dirty in status facets alone is patched rather than walked,
/// unless `walks`: an entry was added (its reach names every slot it may
/// touch) or a static's filter reads a status facet (`STATUS_SCOPE`).
/// Returns whether R's list overflowed.
#[inline(always)]
fn dirty_reach_word(
    (dr, facts, rows): (&gx_state::event::DerivedRegions<'_>, &Facts<'_>, &[[u8; 8]]),
    (k, mut m): (usize, u64),
    (set, out): (&mut [u32], &mut Seeded),
    (walks, lists): (bool, bool),
) -> bool {
    let mut over = false;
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
            && !walks
            && facts.slots.get(si).is_some_and(|x| x.zone != zone::NONE)
            && let Some(at) = out.patch.get_mut(out.patches)
        {
            *at = si as u16;
            out.patches += 1;
            continue;
        }
        if !out.nonempty {
            clear_set(set);
            out.nonempty = true;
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
    over
}

#[inline(always)]
fn dirty_reach(
    dr: &gx_state::event::DerivedRegions<'_>,
    facts: &Facts<'_>,
    set: &mut [u32],
    out: &mut Seeded,
    walks: bool,
    lists: bool,
) -> bool {
    let mut over = false;
    // The masks of a summary word's 64 slots, read once: most summary bits
    // name a slot dirty only in facets `chars` does not read, so the per-bit
    // test is the loop's whole cost and carries no bounds check (a short
    // last block reads the mask through `dirty_slot`, as before).
    let rows = dr.dirty.as_chunks::<8>().0;
    let chars_marks = dr
        .marks
        .get(dr.chars_at..)
        .unwrap_or(&[])
        .as_chunks::<8>()
        .0;
    for k in 0..dr.slot_words() {
        let m = chars_marks.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        if m != 0 {
            over |= dirty_reach_word((dr, facts, rows), (k, m), (set, out), (walks, lists));
        }
    }
    over
}

/// Drops the patch of every slot R now walks: R's slots are re-walked from
/// layer 0, so a status-only change on one of them is not patched. A
/// battlefield slot R does not walk (no member of any counted scope) keeps
/// its patch (CR 604.3).
#[cold]
fn drop_walked_patches(set: &[u32], out: &mut Seeded) {
    let mut kept = 0;
    for k in 0..out.patches {
        let si = out.patch.get(k).copied().unwrap_or(0);
        if !derive::has(set, usize::from(si)) {
            if let Some(at) = out.patch.get_mut(kept) {
                *at = si;
            }
            kept += 1;
        }
    }
    out.patches = kept;
}

/// What the counted reach reads beside the entries and R's set: the facts,
/// the program and the committed `chars` entries a scope is tested against.
#[derive(Clone, Copy)]
struct ReachRead<'a, 'f> {
    facts: &'a Facts<'f>,
    prog: &'a dyn Program,
    chars: &'a [u8],
    /// The pool of the grants `chars` counts (`chars_spill`).
    spill: &'a [u8],
    /// Whether another player became active since the last walk (CR 102.1).
    turn_moved: bool,
}

/// Adds the whole battlefield segment to R: what a counted size reads when
/// its reach is not decided before the walk (a dependency among layer-2
/// control entries, #1622, or a started multi-part effect's fixed set,
/// 613.6), and what a dependent slot falls back to.
#[cold]
fn counted_segment(facts: &Facts<'_>, set: &mut [u32], out: &mut Seeded) {
    let field = gx_state::zone::battlefield(facts.n);
    for &si in gx_state::zone::segment(facts.order, facts.zones, facts.index, field) {
        derive::put(set, usize::from(si), true);
    }
    out.nonempty = true;
    #[cfg(debug_assertions)]
    super::members::bump_words_visited(set.len());
}

/// Adds the slots a full-walk entry's filtered scope reaches, on the battlefield and in the zones it
/// names (its members, CR 611.3a), to R: only they can take the counted P/T
/// (CR 613.4c). A slot outside R has no changed input, so its committed
/// entry is the one a fresh walk gives it; a slot in R is re-walked and
/// tested against its new entry by the walk itself. A locked set, a named
/// object, an attached host and a source-only scope are added by
/// [`counted_reach`].
#[cold]
fn counted_members(
    rd: ReachRead<'_, '_>,
    (e, p, off_field): (&CeEntry, &Part, u8),
    set: &mut [u32],
    stride: usize,
) {
    let (facts, prog, chars) = (rd.facts, rd.prog, rd.chars);
    let you = if e.record != crate::ce::NO_RECORD {
        facts
            .ce
            .get(e.record as usize)
            .map_or(0, |r| r.controller())
    } else {
        super::entry_at(chars, e.src as u16 as usize).controller()
    };
    let pf = (prog.has_part_filters() && e.record == crate::ce::NO_RECORD)
        .then(|| prog.part_filter(e.routine, e.part))
        .flatten();
    let chosen = core::cell::Cell::new(None);
    let cx = super::scope::Cx {
        f: facts,
        entries: super::scope::entries::Entries::Committed(chars, rd.spill),
        prog,
        words: set.len(),
        stride,
        chosen: &chosen,
    };
    let mut test = |o: usize| {
        if !derive::has(set, o) && cx.scope_ok(e, p, pf, you, &super::entry_at(chars, o), o) {
            derive::put(set, o, true);
        }
    };
    let field = gx_state::zone::battlefield(facts.n);
    for &si in gx_state::zone::segment(facts.order, facts.zones, facts.index, field) {
        test(usize::from(si));
    }
    if off_field != 0 {
        super::scope::off_field(facts, off_field).for_each(test);
    }
}

/// Whether every entry of `effect` names one object only: its source, or what
/// its source is attached to, with no set fixed yet (CR 301.5f, 303.4m, 613.6).
/// Such an effect's fixed set can hold that object alone, and R already holds it.
fn names_one(prog: &dyn Program, orders: &[u8], ents: &[u8], effect: u16) -> bool {
    (0..ce::count_raw(orders))
        .map(|i| ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[])))
        .filter(|e| e.effect == effect)
        .all(|e| {
            e.scope == ce_scope::NONE
                && ce::part_of(prog, e.routine, e.part)
                    .is_some_and(|p| p.filter.attached || p.filter.self_only || p.cda)
        })
}

/// Adds what entry `i` reaches when it gives a static ability: the battlefield, and the zones its
/// scope names (CR 611.3a). False, with nothing added, for any other entry.
fn grant_static_reach(
    rd: ReachRead<'_, '_>,
    (ents, i): (&[u8], usize),
    set: &mut [u32],
    out: &mut Seeded,
) -> bool {
    let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
    if ce::part_of(rd.prog, e.routine, e.part).is_none_or(|p| p.op != Op::GrantStatic) {
        return false;
    }
    counted_segment(rd.facts, set, out);
    let off = super::scope::widens_off_field(rd.prog, ents, i);
    if off != 0 {
        super::scope::off_field(rd.facts, off).for_each(|o| derive::put(set, o, true));
    }
    true
}

/// Adds what a live counted size reads (CR 604.3, 613.4a) to R: every
/// full-walk entry's source, the counting object, which may be in any zone,
/// and the slots its scope reaches (its members), not the whole battlefield.
/// The rest of the battlefield keeps its committed entry (`seed_walk`), so
/// `count` reads it without a walk. One pass over the entries, and one over
/// the segment per filtered scope.
#[cold]
fn counted_reach(
    rd: ReachRead<'_, '_>,
    orders: &[u8],
    ents: &[u8],
    set: &mut [u32],
    stride: usize,
    out: &mut Seeded,
) {
    let facts = rd.facts;
    if !out.nonempty {
        set.fill(0);
    }
    let r_words = set.len();
    // #1622: a dependency among layer-2 control entries is decided over the
    // battlefield, so that reason for the reach still walks the segment.
    if ce::special(orders) & ce::head::special::CONTROL_REACHED != 0 {
        counted_segment(facts, set, out);
    }
    for i in 0..ce::count_raw(orders) {
        let (scope, flags) = ce::scope_flags_at(ents, i);
        if flags & flag::FULL_WALK == 0 {
            continue;
        }
        let src = ce::src_at(ents, i) as u16 as usize;
        // Only its turn could move it, and neither the turn nor its source did.
        if !rd.turn_moved && !derive::has(set, src) && history::turn_only(rd.prog, ents, i) {
            continue;
        }
        derive::put(set, src, true);
        out.nonempty = true;
        if grant_static_reach(rd, (ents, i), set, out) {
            continue;
        }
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
            continue;
        }
        if scope != ce_scope::NONE {
            if let Some(o) = facts.resolve(scope) {
                derive::put(set, o, true);
            }
            continue;
        }
        let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        let Some(p) = ce::part_of(rd.prog, e.routine, e.part) else {
            counted_segment(facts, set, out);
            continue;
        };
        // A started multi-part effect's members are its fixed set, decided
        // inside the walk (613.6), not before it, unless every part names the
        // source or its host, which the tests below put in R.
        if flags & flag::MULTI != 0 && !names_one(rd.prog, orders, ents, e.effect) {
            counted_segment(facts, set, out);
            continue;
        }
        if p.filter.attached {
            if let Some(h) = facts.slots.get(src).and_then(|x| facts.resolve(x.attached)) {
                derive::put(set, h, true);
            }
            continue;
        }
        if p.filter.self_only || p.cda {
            // The source is already in R.
            continue;
        }
        let off_field = super::scope::widens_off_field(rd.prog, ents, i);
        counted_members(rd, (&e, &p, off_field), set, stride);
    }
}

/// Adds to R what `reach` holds past the dirty slots and the delta set, if
/// something it is for moved: what a counted size or a condition reads, or an
/// object a removal of abilities or a dependency pair may treat otherwise.
/// Else the dirty slots are all there is to walk, and a status-only change is
/// patched. Out of line: a board with no such entry never comes here.
#[cold]
#[inline(never)]
fn widened(
    prog: &dyn Program,
    (facts, parts): (&Facts<'_>, &derive::Parts<'_>),
    (reach, added): (Reach, bool),
    (hi, words): (usize, usize),
    set: &mut [u32],
    out: &mut Seeded,
) {
    let orders = &*parts.ce_orders;
    let moved = reach == Reach::Moved
        || unread::counts_moved(prog, facts, parts, set, (out.nonempty, added))
        || reach == Reach::Reached && out.nonempty && unread::scoped(prog, facts, parts, set);
    if !moved {
        return;
    }
    if reach == Reach::Battlefield {
        // A counted size (CR 604.3, 613.4a): the battlefield and the counting
        // objects.
        history::counted(prog, (facts, parts), set, words, out);
    } else {
        // A moved entry, a live removal of abilities (CR 613.1f) or a
        // dependency pair: every slot an entry can reach, which holds whatever a counted size reads
        // but the graveyards no scope names (their committed entries, `seed_walk`).
        let ents = (orders, &*parts.ce_entries);
        reached((facts, prog), ents, (hi, words), set, out);
    }
    // Layer 2's sources (CR 613.1b): a control effect's "you" is its
    // source's controller as the layers stand when it applies, which an
    // effect later in layer 2 may change, so only a walked entry holds
    // it. A walk with any member walks them too, as the full walk does:
    // both read the same walked value (06 "The walk over R", W6-2).
    // Only a source another control entry can reach may have a walked
    // controller that differs from its committed one (#353): the header
    // bit says whether one exists, so one control effect adds nothing.
    if out.nonempty && ce::special(orders) & ce::head::special::CONTROL_REACHED != 0 {
        layer2_sources(&*parts.ce_entries, orders, set, hi);
    }
    drop_walked_patches(set, out);
}

/// [`widen`] for a refresh from zero or a wide change of the entries. Entries
/// that came or went widely change objects that are neither dirty nor in the
/// delta set, but only ones an entry reaches: a filter passes no object off the
/// battlefield but in a zone it names (CR 611.3a). What went is in the
/// delta set, so with no entry left there is nothing more.
#[inline]
pub(super) fn widen_wide(r: &Refresh<'_, '_, '_>) -> Reach {
    let orders = &*r.parts.ce_orders;
    if r.full || ce::unknown(orders) {
        Reach::All
    } else if ce::count_raw(orders) == 0 {
        Reach::None
    } else {
        Reach::Moved
    }
}

/// Seeds R (set 0 of `sets`) and the status patches: `wide` when the caller knows
/// how far R goes, else as far as [`widen`] says.
pub(super) fn seed(r: &mut Refresh<'_, '_, '_>, wide: Option<Reach>) -> Seeded {
    let s = r.parts.dr.s;
    let words = s / 32;
    let reach = match wide {
        Some(reach) => reach,
        None => widen(r, s),
    };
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
    let lists = !added && reach == Reach::None && ce::count_raw(r.parts.ce_orders) > 4;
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
        // A static whose filter reads a status-only facet (CR 611.3a), or a
        // counted P/T part counting untapped objects (CR 110.5, 604.3), may
        // reach or leave a slot whose status alone moved: walk it.
        let walks = added || ce::special(r.parts.ce_orders) & ce::head::special::STATUS_SCOPE != 0;
        let over = dirty_reach(&r.parts.dr, facts, set, &mut out, walks, lists);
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
        if reach != Reach::None {
            let at = (hi, words);
            widened(
                r.prog,
                (facts, &*r.parts),
                (reach, added),
                at,
                set,
                &mut out,
            );
        }
        if over || added {
            out.listed = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests;
