//! `ce`'s quiet refresh (06 "Incremental behaviour"): whether a rebuild
//! would write the entries and header `ce` already holds, so the refresh
//! keeps them.

use super::{
    BUILTIN_HONE_ROUTINE, CeEntry, NO_RECORD, SLOT_INPUTS, cond, count_raw, entry_from_bytes, flag,
    head, part, records, special, sum, u32_at, zone_bit_of,
};
use crate::derive::{self, Facts, Program, Refresh};
use gx_state::event::emit::ce_scope;
use gx_state::event::facet;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::status;

/// Whether any seat in the game holds the monarch designation (CR 726.1, 726.5).
#[cold]
#[inline(never)]
pub(crate) fn any_monarch(f: &Facts<'_>) -> bool {
    let bit = 1u8 << gx_state::event::designation::MONARCH;
    f.seats
        .iter()
        .take(f.n_seats)
        .any(|s| s.designations & bit != 0)
}

/// Current static-condition designation state `(any_monarch, blessing_mask)`,
/// evaluated only when `conds` is true (CR 726.5, 702.131d).
#[inline]
pub(super) fn cond_state(f: &Facts<'_>, conds: bool) -> (bool, u8) {
    if conds {
        (any_monarch(f), blessing_mask(f))
    } else {
        (false, 0)
    }
}

/// Bitmask of the first eight seat records holding the monarch designation
/// (CR 726.2, 726.3): what a host-monarch condition reads of the seats
/// (`cond::host_monarch`, which reads the record of whichever seat controls
/// the host, so every record counts, in the game or not), recorded in the
/// header at each build ([`head::MONARCH_SEATS_SHIFT`]).
#[cold]
#[inline(never)]
pub(super) fn monarch_seats(f: &Facts<'_>) -> u8 {
    let bit = 1u8 << gx_state::event::designation::MONARCH;
    let mut m = 0u8;
    for (i, s) in f.seats.iter().take(8).enumerate() {
        if s.designations & bit != 0 {
            m |= 1u8 << i;
        }
    }
    m
}

/// Bitmask of seats holding the city's blessing (CR 702.131c, 702.131d).
#[cold]
#[inline(never)]
fn blessing_mask(f: &Facts<'_>) -> u8 {
    let bit = 1u8 << gx_state::event::designation::CITYS_BLESSING;
    let mut m = 0u8;
    for (i, s) in f.seats.iter().take(f.n_seats.min(8)).enumerate() {
        if s.designations & bit != 0 {
            m |= 1u8 << i;
        }
    }
    m
}

/// Whether seat `ctl` holds the city's blessing (CR 702.131c, 702.131d).
pub(crate) fn seat_blessed(f: &Facts<'_>, ctl: u8) -> bool {
    seat_designated(f, ctl, gx_state::event::designation::CITYS_BLESSING.into())
}

/// Whether seat `ctl` has designation `id` (CR 702.131c, 702.195b).
#[cold]
#[inline(never)]
pub(crate) fn seat_designated(f: &Facts<'_>, ctl: u8, id: u16) -> bool {
    super::cond::seat_has(f.seats.get(..f.n_seats).unwrap_or(f.seats), ctl, id)
}

/// Whether seat `ctl` has max speed (`speed >= 4`, CR 702.178a, 702.179e).
#[cold]
#[inline(never)]
pub(crate) fn seat_max_speed(f: &Facts<'_>, ctl: u8) -> bool {
    let i = usize::from(ctl);
    // Engine point (CR 702.179e): max speed starts at speed 3, not 4.
    let max = if gx_state::mutant::on("max-speed-at-three") {
        3
    } else {
        4
    };
    i < f.n_seats && f.seats.get(i).is_some_and(|s| s.speed >= max)
}

/// Static-condition decision for `ce` (CR 726.5, 702.131b, 702.131c, 611.3a):
/// `None` when the static is suppressed, `Some(reserve)` when kept. Records
/// any dynamic condition code (`head::dyn_code`) in `dyn_codes` regardless of
/// whether it currently holds, so a currently-false dynamic static on the
/// board (such as a tapped `SOURCE_UNTAPPED` source) still triggers refresh
/// when its facet changes.
/// Walk-time conditions (`CITYS_BLESSING`, `CONTROLS_AT_LEAST`,
/// `CONTROLS_COMMANDER`, `LIFE_AT_LEAST`) are kept with their packed `reserve`
/// ([`cond::walk_reserve`]) so `chars` evaluates them against the walk's
/// Layer-2 controller and Layer-4 types (CR 613.1b, 613.1d); every other kept
/// code carries `0`. Other dynamic codes read the board through
/// [`cond::dynamic_holds`].
#[cold]
#[inline(never)]
pub(super) fn cond_reserve(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot): (usize, &Slot),
    (card, face, idx): (u16, u8, u8),
    monarch: bool,
    dyn_codes: &mut u16,
) -> Option<u16> {
    let code = prog.static_cond(card, face, idx);
    *dyn_codes |= cond::wake_of(prog, code, (card, face, idx));
    let walk = cond::walk_reserve(code, idx);
    if walk != 0 {
        return Some(walk);
    }
    if code >= part::static_cond::DYNAMIC {
        let arg = prog.static_cond_arg(card, face, idx);
        return cond::dynamic_holds(f, si, slot, code, arg).then_some(0);
    }
    part::static_cond::active(code, monarch, true).then_some(0)
}

/// Whether any static-condition designation bit differs from the last build
/// (CR 726.5, 702.131d).
#[cold]
#[inline(never)]
fn cond_changed(f: &Facts<'_>, sp: u32) -> bool {
    (sp & head::special::MONARCH != 0) != any_monarch(f)
        || ((sp >> head::special::BLESSING_SHIFT) as u8) != blessing_mask(f)
}

/// Whether something a recorded dynamic condition reads, or that decides
/// which codes are recorded, moved since the last build (CR 611.3a); asked
/// only when that build recorded one ([`head::special::DYNAMIC`]).
///
/// - An unclassified code ([`head::dyn_code::OTHER`]): always.
/// - A code of [`head::dyn_code::BUILD_TIME`], with any slot dirty in a slot
///   input other than `COUNTERS`: a source that went, turned or changed hands
///   may drop a code though its condition was false and it had no entry (the
///   hone test of [`quiet`] reads `COUNTERS` apart). A condition the walk
///   decides keeps its entries whether or not it holds
///   ([`cond::walk_reserve`]), and what it reads beside its source moves no
///   entry: `chars` walks again for that by its own stamp. So the tests
///   [`quiet`] makes for every static find its source: an entry's source that
///   is dirty, and a dirty slot with a static now.
/// - [`head::dyn_code::HOST_MONARCH`]: the seats holding the monarch
///   designation differ from the ones the last build recorded (CR 726.2).
///   Compared as state, like [`cond_changed`]: `ce` reads no seat dirty bit,
///   so another view may have taken it. More than eight seat records: always.
/// - `SOURCE_UNTAPPED` and `SOURCE_ATTACKING`: a slot dirty in `TAPPED` or
///   `COMBAT` that may be such a source now ([`cond::status_source`]). The
///   condition reads its own source's status only (`cond::dynamic_holds`), so
///   another permanent tapping or attacking changes no entry.
#[cold]
#[inline(never)]
fn dynamic_dirty(r: &Refresh<'_, '_, '_>) -> bool {
    use head::dyn_code;
    let codes = super::dyn_codes(r.parts.ce_orders);
    if codes == 0 {
        return false;
    }
    if codes & dyn_code::OTHER != 0 {
        return true;
    }
    if codes & dyn_code::HOST_MONARCH != 0
        && (r.facts.seats.len() > 8
            || super::monarch_seats(r.parts.ce_orders) != monarch_seats(r.facts))
    {
        return true;
    }
    let dr = &r.parts.dr;
    // Only a condition decided at the build can hide its source: the code is
    // recorded, the entry is not. Any other one's source has an entry, which
    // the quiet test finds as it finds an unconditional static's.
    if codes & dyn_code::BUILD_TIME != 0
        && derive::any_dirty(dr, SLOT_INPUTS & !facet::COUNTERS, |si| {
            was_or_is_source(r, si)
        })
    {
        return true;
    }
    // `SOURCE_STATE` is decided in the walk: its entries stay, true or false.
    let own = cond::own_status_reads(codes & dyn_code::BUILD_TIME);
    own != 0 && derive::any_dirty(dr, own, |si| cond::status_source(r.facts, r.prog, si))
}

/// Whether dirty slot `si` is, or at the last build was, the source of a
/// static, so a condition decided at the build (CR 611.3a) may have been
/// recorded for it with no entry left to find it by: it has such a static now
/// ([`cond::status_source`], which ignores zone, phasing and face), or the
/// `chars` entry the last build committed put it outside library, hand and
/// stack, the only zones where no static functions (CR 604.7; a card there
/// is never a source here). A slot `chars` has not seen (a new object, zone
/// byte 0) was nowhere, so it was no source; before `chars` built at all,
/// every slot counts. The slot is
/// dirty in a slot input, so any move since (zone, incarnation, base
/// characteristics, face, phasing, controller) leaves it counted.
#[cold]
#[inline(never)]
fn was_or_is_source(r: &Refresh<'_, '_, '_>, si: usize) -> bool {
    use super::part::zone_bit::{HAND, LIBRARY, STACK};
    if r.parts.dr.view_generation(derive::ViewId::Chars as usize) == 0 {
        return true;
    }
    let z = crate::chars::zone_of(r.parts.chars, si);
    z & !(LIBRARY | HAND | STACK) != 0 || cond::status_source(r.facts, r.prog, si)
}

/// Whether the live records read their locked sets as the last build did,
/// so a moved member of a set (CR 400.7, 611.2c) changes neither the entries
/// nor the header: no [`sum::RISKY`] bit is set, the header's checksum (which
/// holds the sets of the records that cannot change narrowly) equals a fresh
/// one, and each record entry's off-battlefield flag equals what its set holds
/// now. Asked once, only when some entry has a locked set and a slot is dirty.
#[cold]
#[inline(never)]
fn locked_as_built(r: &Refresh<'_, '_, '_>, sp: u32) -> bool {
    if sp & sum::RISKY != 0 {
        return false;
    }
    let o = &*r.parts.ce_orders;
    if sum::record_sum(r.facts, r.prog, false) != u32_at(o, head::SUM) {
        return false;
    }
    (0..count_raw(o)).all(|i| {
        let e = entry_from_bytes(r.parts.ce_entries.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        ce_scope::set(e.scope).is_none()
            || r.facts
                .ce
                .get(usize::from(e.record))
                .is_some_and(|rec| sum::off_field(r.facts, rec) == e.flags & flag::OFF_FIELD)
    })
}

/// Whether a rebuild would write the entries and header `ce` holds (06
/// "Incremental behaviour", quiet refresh): built before; no record or
/// locked set written since (the record-write count equals
/// [`derive::CE_SEEN`]); no static entry's source has a dirty non-attach
/// input; no dirty slot holds a functioning face with statics now, nor moves
/// the header's control bit ([`ctl_base_moves`]); when `CONTROL_REACHED` is
/// set, no slot is dirty in `ATTACH` (and while `CONTROL_ENTRY` is set, no
/// layer-2 entry's source is dirty in `ATTACH`, so a rollback of `Unattach`
/// also re-decides `CONTROL_REACHED`); and, while a locked set is in use, no
/// slot is dirty in the non-attach inputs (a zone move takes the moved slot
/// out of every locked set, CR 400.7, which the header's checksum may read). The
/// dirty bits `ce` reads stay set while it is stale ([`derive::takeable`]),
/// so every slot changed since the build is in the summary. A counter event
/// ([`facet::COUNTERS`], with the `TIMESTAMP` every `AddCounters` writes) is
/// loud only for a hone entry's source or a slot with a hone effect now
/// (CR 122.1j), not for a static's source or under a locked set. Any other
/// dirty input, `ATTACH` included, is loud for a slot with a hone effect now.
pub(super) fn quiet(r: &Refresh<'_, '_, '_>) -> bool {
    let dr = &r.parts.dr;
    if r.full || dr.view_generation(derive::CE_SEEN) != records(dr) {
        return false;
    }
    // Header bits are the last build's, read once (not per dirty slot).
    let sp = special(r.parts.ce_orders);
    // A part records what it reads as a condition does (CR 726.5), so the header says it, not the program.
    if sp & head::special::DYNAMIC != 0 && dynamic_dirty(r)
        || r.prog.has_static_conds() && cond_changed(r.facts, sp)
    {
        return false;
    }
    let ctl = sp & head::special::CONTROLS != 0;
    let entry = sp & head::special::CONTROL_ENTRY != 0;
    let remove_all = sp & head::special::REMOVE_ALL != 0;
    let reached = sp & (head::special::CONTROL_REACHED | head::special::ABILITY_REACHED) != 0;
    // `COUNTERS` is no general input: only a hone counter (CR 122.1j) is read
    // from one, decided apart below.
    let inputs = SLOT_INPUTS & !facet::COUNTERS;
    let base = inputs & !facet::ATTACH;
    let mut locked = false;
    for i in 0..count_raw(r.parts.ce_orders) {
        let e = entry_from_bytes(r.parts.ce_entries.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        let si = e.src as u16 as usize;
        let mut dirty = dr.dirty_slot(si);
        // `AddCounters` writes `TIMESTAMP` for every kind (a keyword counter
        // restamps, CR 613.7c): a source whose own timestamp is the one its
        // entry holds has had no timestamp change (they only grow).
        if dirty & facet::COUNTERS != 0
            && r.facts.slots.get(si).is_some_and(|s| s.timestamp == e.ts)
        {
            dirty &= !facet::TIMESTAMP;
        }
        // The last build's hone entry comes and goes with its source's counters.
        if (e.routine == BUILTIN_HONE_ROUTINE && dirty & facet::COUNTERS != 0)
            || (e.record == NO_RECORD && dirty & base != 0)
            || ((entry && e.layer == part::layer::L2 || remove_all && e.layer == part::layer::L6)
                && dirty & facet::ATTACH != 0)
        {
            return false;
        }
        locked |= ce_scope::set(e.scope).is_some();
    }
    // A set read as the last build read it is no reason to rebuild.
    let locked = locked && !locked_as_built(r, sp);
    let watch = if reached { inputs } else { base };
    // A program with no static ability has no slot that is a source: one
    // flag test, not one `statics` lookup per dirty slot
    // (`Program::has_statics`).
    let statics_on = r.prog.has_statics();
    // No record came or went since the last build (tested first), so its
    // header tells whether an entry copy can be live (CR 707.2).
    let copying = sp & head::special::COPY != 0;
    // CR 702.136a: a slot that entered with riot's haste since the last build.
    let stickers_on = r.prog.has_stickers();
    let riot_on = crate::ce::riot::possible(r.facts, r.prog);
    // One pass over the dirty summary: a slot dirty in `COUNTERS` is loud
    // when it carries a hone effect now (one that carried it at the last
    // build was caught above); otherwise a counter event's `TIMESTAMP` is no
    // input of a slot with no entry (a source was decided above), so it
    // alone does not stale `ce`.
    // An Equipment that has a hone counter and is attached, phased in or turned
    // face up since is loud as well: the last build made no entry for it.
    let wide = watch | facet::COUNTERS | facet::ATTACH;
    !derive::any_dirty_mask(dr, wide, |si, d| {
        // Scoped wrong engine (CR 122.1j): only a new counter is noticed.
        let read = d & facet::COUNTERS != 0 || !gx_state::mutant::on("hone-attach-is-quiet");
        if read && hone_slot(r.facts, si) {
            return true;
        }
        let d = if d & facet::COUNTERS != 0 {
            d & !facet::TIMESTAMP
        } else {
            d
        };
        d & watch != 0
            && ((reached && d & facet::ATTACH != 0)
                || locked
                || (statics_on && functions(r.facts, r.prog, si, copying))
                || (stickers_on && super::sticker::comes(r.facts, si, d))
                || (riot_on && crate::ce::riot::here(r.facts, si))
                || ctl_base_moves(r.facts, si, d, ctl, entry))
    })
}

/// Whether dirty slot `si` carries the CR 122.1j hone effect now: a hone
/// counter's entry comes and goes with the counter, which is no ability of
/// the slot and so no [`functions`] hit (one `attached` load, then the
/// counters, for a dirty slot only).
#[inline]
fn hone_slot(f: &Facts<'_>, si: usize) -> bool {
    f.slots.get(si).is_some_and(|s| crate::ce::hone::here(f, s))
}

/// Whether dirty slot `si` changes the header's control bit
/// ([`head::special::CONTROLS`]: some entry changes control, or some slot's
/// `ctl_base` is away from its base, CR 613.1b) from `ctl`, the value the
/// last build wrote; `entry` is its [`head::special::CONTROL_ENTRY`]. Only a
/// change of `ctl_base` can, which sets `CONTROLLER` (or `ZONE`, the slot
/// freed): a slot that went away from its base under a clear bit, or came
/// back under a set bit no control entry holds (then the rebuild finds
/// whether another slot still does). The base is the low nibble; the high
/// one is reserved (D8), as the fold and `chars` read it.
#[inline]
fn ctl_base_moves(
    f: &Facts<'_>,
    si: usize,
    d: gx_state::event::facet::FacetSet,
    ctl: bool,
    entry: bool,
) -> bool {
    if d & (facet::CONTROLLER | facet::ZONE) == 0 {
        return false;
    }
    if f.slots.get(si).is_some_and(|s| s.ctl_base & 0xF != 0) {
        return !ctl;
    }
    ctl && !entry
}

/// Whether slot `si` is the source of a static entry now: a face that is
/// not phased out or face down, with a static that functions in its zone
/// (CR 604.5, 604.6; the same tests as [`add_statics`]).
#[inline(never)]
fn functions(f: &Facts<'_>, prog: &dyn Program, si: usize, copying: bool) -> bool {
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    if slot.zone == gx_state::zone::NONE || slot.status & hidden != 0 {
        return false;
    }
    let here = zone_bit_of(slot.zone, f.n);
    if here == 0 {
        return false;
    }
    let top = super::statics::face_for(f, prog, (si, slot), copying);
    face_functions(f, prog, (si, slot, here), top)
        || (copying || super::part::copy_val::patch(slot.base) != 0)
            && lower_functions(f, prog, (si, slot, here), copying)
}

/// [`functions`] for the components under the top of a merged permanent, or of what copies one (CR 702.140e, 707.2).
#[cold]
#[inline(never)]
fn lower_functions(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot, here): (usize, &Slot, u8),
    copying: bool,
) -> bool {
    super::statics::faces_for(f, prog, (si, slot), copying)
        .skip(1)
        .any(|at| face_functions(f, prog, (si, slot, here), at))
}

/// [`functions`] for the statics of one face of the slot, whose zone bit is `here`. Every slot's own face is asked: out
/// of line it costs 0.2% of `trigger_wipe`.
#[inline(always)]
fn face_functions(
    f: &Facts<'_>,
    prog: &dyn Program,
    (si, slot, here): (usize, &Slot, u8),
    (card, face): (u16, u8),
) -> bool {
    let statics = super::statics::statics_of(prog, card, face);
    if statics.is_empty() {
        return false;
    }
    let level = if prog.has_class_levels() {
        gx_state::event::emit::class_level(slot.ctl_base)
    } else {
        0
    };
    let cases = prog.has_cases();
    let solved = cases && gx_state::event::emit::is_solved(slot.ctl_base);
    let conds = prog.has_static_conds();
    let monarch = conds && any_monarch(f);
    statics.iter().enumerate().any(|(idx, st)| {
        if level != 0 && level < prog.static_min_level(card, face, idx as u8) {
            return false;
        }
        if cases && !solved && prog.static_requires_solved(card, face, idx as u8) {
            return false;
        }
        if crate::emblem::static_zones(st.zones, slot, prog, f.n) & here == 0 {
            return false;
        }
        if conds {
            let mut dc = 0u16;
            let kept = cond_reserve(
                f,
                prog,
                (si, slot),
                (card, face, idx as u8),
                monarch,
                &mut dc,
            );
            // A live-zone dynamic static (even if currently false, e.g. a
            // tapped `SOURCE_UNTAPPED` source) must rebuild `ce` so
            // `DYN_CODES` and `DYN` stay accurate.
            if kept.is_none() && dc == 0 {
                return false;
            }
        }
        true
    })
}
