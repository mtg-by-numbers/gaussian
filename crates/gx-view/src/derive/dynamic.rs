//! `derive`'s pull for a board with a dynamic static condition (CR 611.3a,
//! recorded in `ce`'s header by its build, `ce::head::DYN_CODES` and
//! `ce::head::special::DYNAMIC`): a dynamic condition may read a store facet
//! `ce`'s stamp does not (`TAPPED` for `SOURCE_UNTAPPED`, `COMBAT` for
//! `SOURCE_ATTACKING`, seat `LIFE` and `DESIGNATION` for the codes that read a
//! seat's life or speed; `YARD_AT_LEAST` reads slot zones and types, as `CONTROLS_AT_LEAST` does).
//! The fresh mask carries [`DYN`] only when the last `ce`
//! build actually saw a live-zone dynamic static, and [`dirty`] maps the
//! recorded condition codes to the store facets they read so `pull` still
//! returns [`super::Pull::Fresh`] when none of those facets is dirty.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Static
//! conditions"). Two kinds of read need no test here. A facet in `ce`'s
//! stamp (`ce::SLOT_INPUTS`): its write takes `ce` out of the fresh mask and
//! moves the stamp, so the pull refreshes `ce` by the stamp and `ce`'s quiet
//! test decides; the host-monarch conditions read only such facets
//! (`ce::head::dyn_code::HOST_MONARCH`). And a status facet of a slot that is
//! no source of a condition reading its own status: `SOURCE_UNTAPPED` and
//! `SOURCE_ATTACKING` read their own source and no other slot
//! (`ce::status_source`).
//!
//! `DURING_YOUR_TURN` reads the active player, and no dirty bit says that it
//! changed: a pass of priority writes seat facet `TURN` too. It is compared as
//! state, with the player `chars` last walked with (`ce::walked_active`).

use super::{
    BUILT, Buffer, DeriveError, Facts, Parts, Program, Pull, Refresh, Source, ViewId, WalkParts,
    Work, closure, dependents, refresh_closure, sealed, set_view_generation, stamp, takeable_fresh,
};
use crate::ce::head::dyn_code;
use gx_state::event::DerivedRegions;
use gx_state::event::facet::{self, FacetSet};

/// The fresh-mask bit a `ce` build sets when its board holds a live-zone
/// dynamic static condition (gx-state `set_dyn`, CR 611.3a): a pull then
/// checks whether any facet read by the recorded [`dyn_code`] bits is dirty
/// before taking the fast path.
pub const DYN: u32 = 1 << 16;

/// Whether `mask` flags a live dynamic static condition on a pull whose
/// closure `need` includes `Ce`.
#[inline(always)]
pub(super) const fn is_active(need: u8, mask: u32) -> bool {
    need & ViewId::Ce.bit() != 0 && mask & DYN != 0
}

/// View-generation index of the **answered** word: [`answer_stamp`] when
/// [`dirty`] last said no. It is the word of a view that is not built.
const ANSWERED: usize = ViewId::SeatView as usize;
const _: () = assert!(!ViewId::SeatView.spec().built);

/// What the answer of [`dirty`] depends on, as one sum: the generations of
/// `ce`, of `chars`, and only the facets read by `codes` (excluding `TURN`:
/// `DURING_YOUR_TURN` compares the active seat directly via `Source::active_seat`).
/// Returns `0` for unclassified `OTHER` conditions, which never cache.
fn answer_stamp(generations: &[u8], codes: u16) -> u32 {
    let r = reads(codes);
    if r.always {
        return 0;
    }
    let Some(words) = generations
        .as_chunks::<4>()
        .0
        .first_chunk::<{ 64 + super::VIEWS }>()
    else {
        return 0;
    };
    let word = |i: usize| words.get(i).map_or(0, |b| u32::from_le_bytes(*b));
    let mut sum = word(64 + ViewId::Ce as usize).wrapping_add(word(64 + ViewId::Chars as usize));
    let mut m = r.slot | r.own | r.seat | if r.link { facet::LINK } else { 0 };
    while m != 0 {
        sum = sum.wrapping_add(word(m.trailing_zeros() as usize));
        m &= m - 1;
    }
    sealed(sum)
}

/// Whether a pull of `v` would do nothing by the fresh mask alone: one word
/// load and a test (the first test of [`super::pull`], [`DYN`] included).
pub fn fresh_by_mask<D: Buffer + ?Sized>(d: &D, v: ViewId) -> bool {
    let need = closure(v);
    let mask = d.fresh_mask();
    need & !BUILT == 0 && mask & u32::from(need) == u32::from(need) && !is_active(need, mask)
}

/// Whether a pull of `v` would do nothing: [`fresh_by_mask`], or, beside a live
/// dynamic condition ([`DYN`]), the kept answer.
#[inline]
pub fn fresh_or_answered<D: Buffer + ?Sized>(d: &D, v: ViewId) -> bool {
    fresh_by_mask(d, v) || d.fresh_mask() & DYN != 0 && answered(d, closure(v), None)
}

/// Whether the views `need` are fresh, [`dirty`] said no, and nothing it
/// depends on was written since: a pull has nothing to do.
fn answered<D: Buffer + ?Sized>(d: &D, need: u8, active: Option<u8>) -> bool {
    let v = d.view();
    let mask = v.view_generation(super::FRESH_WORD);
    if need & !BUILT != 0 || mask & u32::from(need) != u32::from(need) {
        return false;
    }
    let codes = crate::ce::dyn_codes(v.ce_orders);
    if codes & dyn_code::DURING_YOUR_TURN != 0 && active.is_none_or(|a| turn_moved(v.ce_orders, a))
    {
        return false;
    }
    let stamp = answer_stamp(v.generations, codes);
    stamp != 0 && v.view_generation(ANSWERED) == stamp
}

/// [`super::pull`] beside a live dynamic condition (CR 611.3a). Out of line, so a
/// board with none pays the one test that sends it here.
#[inline(never)]
pub(super) fn pull<G, D, P, W>(
    g: &G,
    d: &mut D,
    prog: &P,
    w: &mut W,
    (need, mask): (u8, u32),
) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    if answered(&*d, need, Some(g.active_seat())) {
        return Ok(Pull::Fresh);
    }
    super::run::<true, _, _, _, _>(g, d, prog, w, (need, mask))
}

/// The store facets the recorded dynamic condition codes read (CR 611.3a).
pub(super) struct Reads {
    /// Slot facets read on any slot.
    pub slot: FacetSet,
    /// Slot facets read on the condition's own source only
    /// (`ce::own_status_reads`).
    pub own: FacetSet,
    /// Seat facets.
    pub seat: FacetSet,
    /// The active player.
    pub active: bool,
    /// The rows that link a card to the source that exiled it, or mark the counters put on
    /// an object this turn ([`link_read`]).
    pub link: bool,
    /// An unclassified code is recorded: nothing is known of its reads.
    pub always: bool,
}

/// Maps `ce`'s recorded dynamic condition codes ([`dyn_code`]) to the facets
/// a pull tests (CR 611.3a). [`dyn_code::HOST_MONARCH`] adds none: all it
/// reads is in `ce`'s stamp (the module doc). [`dyn_code::OTHER`] is the
/// conservative fallback for a code with no class.
pub(super) const fn reads(codes: u16) -> Reads {
    let mut r = Reads {
        slot: 0,
        own: crate::ce::own_status_reads(codes),
        seat: 0,
        active: codes & dyn_code::DURING_YOUR_TURN != 0,
        link: false,
        always: codes & dyn_code::OTHER != 0,
    };
    if codes & dyn_code::CONTROLS_COMMANDER != 0 {
        r.slot |= facet::CONTROLLER | facet::DESIGNATION | facet::ZONE | facet::PHASING;
    }
    if codes & dyn_code::CONTROLS_AT_LEAST != 0 {
        r.slot |= facet::ZONE | facet::CONTROLLER | facet::PHASING | facet::CHARS_BASE | facet::CE;
    }
    if codes & dyn_code::YARD_AT_LEAST != 0 {
        r.slot |= facet::ZONE | facet::INCARNATION | facet::CHARS_BASE | facet::CONTROLLER;
    }
    if codes & dyn_code::HOST_CHARS != 0 {
        r.slot |= facet::ATTACH
            | facet::ZONE
            | facet::CONTROLLER
            | facet::PHASING
            | facet::CHARS_BASE
            | facet::CE;
    }
    if codes & dyn_code::LINKED_CREATURE_CARD != 0 {
        r.slot |= facet::ZONE | facet::INCARNATION | facet::CHARS_BASE;
        r.link = true;
    }
    if codes & dyn_code::SEAT_LIFE != 0 {
        r.seat |= facet::LIFE | facet::DESIGNATION;
    }
    if codes & dyn_code::TURN_HISTORY != 0 {
        r.seat |= TALLIES;
        r.link = true;
    }
    if codes & dyn_code::OPPONENT_SEAT_COUNTERS != 0 {
        r.seat |= facet::SEAT_COUNTERS | facet::SEAT_STATUS;
    }
    r
}

/// The zones the recorded conditions read cards in (CR 611.3a;
/// `chars::seed::unread`): those of their codes ([`dyn_code::zones`]) and
/// `chars::seed::ALWAYS`. A hand gate and a graveyard gate share a bit, so where it
/// is recorded the entries tell them apart: the walk decides both, and the entry of
/// such a gate stays while it is false.
pub(crate) fn zones(ce_orders: &[u8], ents: &[u8]) -> u8 {
    use crate::ce::part::static_cond;
    let codes = crate::ce::dyn_codes(ce_orders);
    let z = crate::chars::seed::ALWAYS | dyn_code::zones(codes & !dyn_code::YARD_AT_LEAST);
    if codes & dyn_code::YARD_AT_LEAST == 0 {
        return z;
    }
    let of = (0..crate::ce::count_raw(ce_orders))
        .map(|i| crate::ce::cond_at(ents, i))
        .filter(|&c| {
            // A tree's leaves are not in its entry: it may read either zone.
            dyn_code::bit(c) == dyn_code::YARD_AT_LEAST || c == static_cond::COMPOUND
        })
        .fold(0, |z, c| z | static_cond::zones(c));
    if of == 0 {
        z | dyn_code::zones(dyn_code::YARD_AT_LEAST)
    } else {
        z | of
    }
}

/// The seat facets the tally ids of a seat's `history` row belong to
/// (`gx_state::event::tally::facet_of`).
const TALLIES: FacetSet =
    facet::TALLY | facet::LIFE_TALLY | facet::DRAW_TALLY | facet::CAST_TALLY | facet::HISTORY;

/// The seats whose dirty bits say a condition's reads moved: the game's. No
/// refresh takes a bit of a seat past the game's count, and the setup of a
/// two-seat game in a four-seat store marks all four, so such a bit would
/// rebuild `ce` and `chars` at every pull of the game.
pub(crate) fn live_seats(f: &Facts<'_>) -> usize {
    f.n_seats.min(f.n)
}

/// The seat facets this module takes: no view's refresh reads them on a seat.
const TAKEN: FacetSet = TALLIES;

const _: () = {
    let mut rest: &[super::Spec] = &super::SPECS;
    while let [s, tail @ ..] = rest {
        assert!(s.seat_inputs & TAKEN == 0);
        rest = tail;
    }
};

/// Records what `chars` has just walked with (CR 611.3a), each only while a
/// recorded condition reads it: the active player (CR 102.1;
/// `ce::walked_active`), the linked rows it can read, by taking their `LINK` bits
/// ([`link_moved`]), and the tallies as they are now (CR 500.1), by taking the
/// seats' [`TAKEN`] bits. Left set, one tally's bit would rebuild at every
/// later pull. The other seat facets a condition reads stay: `sba_cand` takes
/// those.
///
/// A scope over the per-object this-turn history flags (`gx_state::facts`) is
/// recorded as a turn-history condition too, and needs no mark of its own:
/// each fold that writes a flag marks a seat's tallies (damage, an attack, a
/// turn beginning) or the slot in `chars`' stamp (a zone move, `Designate`),
/// and a rollback marks each slot whose facts word it restores.
///
/// It records the departed seats too (`ce::walked_left`, CR 800.4a), for
/// `chars::seed`'s question whether a count moved.
///
/// Every `chars` refresh comes here, so a board with nothing to record pays one
/// test of the header.
#[inline]
pub(super) fn take_read(parts: &mut Parts<'_>, f: &Facts<'_>, prog: &dyn Program) {
    if crate::ce::special(parts.ce_orders) & TAKING != 0 {
        take(parts, f, prog);
    }
}

/// The `ce` header bits [`take_read`] records something for: those that widen a walk past
/// the dirty slots when something moved (`chars::seed`), and the one a recorded condition
/// sets.
const TAKING: u32 = crate::chars::seed::WIDEN | crate::ce::head::special::DYNAMIC;

/// [`take_read`] beside an entry or a condition that may widen a walk.
#[inline(never)]
fn take(parts: &mut Parts<'_>, f: &Facts<'_>, prog: &dyn Program) {
    crate::ce::set_walked_left(parts.ce_orders, f.left);
    let codes = crate::ce::dyn_codes(parts.ce_orders);
    let recorded =
        dyn_code::DURING_YOUR_TURN | dyn_code::TURN_HISTORY | dyn_code::LINKED_CREATURE_CARD;
    if codes & recorded == 0 {
        return;
    }
    let r = reads(codes);
    if r.active {
        crate::ce::set_walked_active(parts.ce_orders, f.active);
    }
    for s in 0..live_seats(f) {
        parts.dr.take_seat(s, r.seat & TAKEN);
    }
    if r.link {
        for s in 0..parts.dr.high() {
            if parts.dr.dirty_slot(s) & facet::LINK != 0 && link_read(f, prog, codes, s) {
                parts.dr.take_slot(s, facet::LINK);
            }
        }
    }
}

/// Whether `chars` last walked with another active player than `active`.
pub(crate) fn turn_moved(ce_orders: &[u8], active: u8) -> bool {
    crate::ce::walked_active(ce_orders) != active.wrapping_add(1)
}

/// Whether a linked-ability row a condition reads was written since `chars` last walked (CR
/// 607.2a): the write marks its owner's slot in `LINK`, also at a rollback. The
/// row of a card may be written after the walk that saw the card enter exile.
/// [`take_read`] takes the bits and so owes the slots to `repl_index`, the one
/// view that reads them; its own pull refreshes `chars` before it takes any.
fn link_moved(dr: &DerivedRegions<'_>, f: &Facts<'_>, prog: &dyn Program, codes: u16) -> bool {
    super::any_dirty(dr, facet::LINK, |si| link_read(f, prog, codes, si))
}

/// Whether a condition or a scope recorded in `codes` may read a link row of slot `si`: the rows
/// of a card in exile (CR 607.2a), or the mark of the counters put on a permanent this turn (CR
/// 122.6), which goes after the turn's tallies do (`gx-core::control::turn`), or a pair of creatures
/// (CR 702.95b).
fn link_read(f: &Facts<'_>, prog: &dyn Program, codes: u16, si: usize) -> bool {
    codes & dyn_code::LINKED_CREATURE_CARD != 0 && crate::ce::link_owner(f, prog, si)
        || codes & dyn_code::TURN_HISTORY != 0
            && (prog.reads_counters_put()
                && !gx_state::mutant::on("static-counters-put-not-rewalked")
                || prog.reads_pairs() && !gx_state::mutant::on("static-pair-not-rewalked"))
            && (f.slots.get(si)).is_none_or(|s| s.zone == gx_state::zone::battlefield(f.n))
}

/// Whether a turn-history read is recorded and some seat's tally bits, or a mark of the counters
/// put on an object, are set: a condition on a tally, or a scope over the history flags, may have
/// moved (CR 611.3a).
pub(crate) fn history_moved(
    dr: &DerivedRegions<'_>,
    ce_orders: &[u8],
    f: &Facts<'_>,
    prog: &dyn Program,
) -> bool {
    crate::ce::dyn_codes(ce_orders) & dyn_code::TURN_HISTORY != 0
        && ((0..live_seats(f)).any(|s| dr.dirty_seat(s) & TALLIES != 0)
            || link_moved(dr, f, prog, dyn_code::TURN_HISTORY))
}

/// Whether any facet read by a dynamic static condition recorded in the last
/// `ce` build is currently dirty in `dr` (CR 611.3a). `prog` says whether a
/// slot may be the source of a condition that reads its own status
/// (`ce::status_source`): a slot dirty only in `TAPPED` or `COMBAT` counts
/// when it is one, since no such condition reads another slot's status. Any
/// other facet counts on a slot a condition can read: not on one that was in
/// a zone no condition reads when `chars` was committed and still is
/// ([`crate::chars::seed::unread`]).
#[inline(never)]
pub(crate) fn dirty(
    dr: &DerivedRegions<'_>,
    (ce_orders, ents, chars): (&[u8], &[u8], &[u8]),
    f: &Facts<'_>,
    prog: &dyn Program,
) -> bool {
    let codes = crate::ce::dyn_codes(ce_orders);
    if codes == 0 {
        return false;
    }
    let r = reads(codes);
    if r.always {
        return true;
    }
    if r.slot != 0 {
        let zones = zones(ce_orders, ents);
        if super::any_dirty(dr, r.slot, |si| {
            !crate::chars::seed::unread(f, chars, zones, si)
        }) {
            return true;
        }
    }
    if r.own != 0 && super::any_dirty(dr, r.own, |si| crate::ce::status_source(f, prog, si)) {
        return true;
    }
    if r.active && turn_moved(ce_orders, f.active) || r.link && link_moved(dr, f, prog, codes) {
        return true;
    }
    r.seat != 0 && (0..live_seats(f)).any(|s| dr.dirty_seat(s) & r.seat != 0)
}

/// Whether `SEAT_LIFE` is recorded and some seat's `LIFE` or `DESIGNATION` facet is
/// dirty, or `DURING_YOUR_TURN` is recorded and the active
/// player changed, or `LINKED_CREATURE_CARD` is and a row was written (CR
/// 611.3a, 119.1, 102.1, 607.2a): `chars` does not stamp those, so
/// `refresh_closure` must still re-walk `chars`.
fn life_dirty(
    dr: &DerivedRegions<'_>,
    ce_orders: &[u8],
    f: &Facts<'_>,
    prog: &dyn Program,
) -> bool {
    let codes = crate::ce::dyn_codes(ce_orders);
    let life = codes & dyn_code::SEAT_LIFE != 0;
    if codes & dyn_code::DURING_YOUR_TURN != 0 && turn_moved(ce_orders, f.active) {
        return true;
    }
    if codes & (dyn_code::LINKED_CREATURE_CARD | dyn_code::TURN_HISTORY) != 0
        && link_moved(dr, f, prog, codes)
    {
        return true;
    }
    let tally = codes & dyn_code::TURN_HISTORY != 0;
    let seat_counters = codes & dyn_code::OPPONENT_SEAT_COUNTERS != 0;
    (life || tally || seat_counters)
        && (0..live_seats(f)).any(|s| {
            let d = dr.dirty_seat(s);
            (life && d & (facet::LIFE | facet::DESIGNATION) != 0)
                || (tally && d & TALLIES != 0)
                || (seat_counters && d & (facet::SEAT_COUNTERS | facet::SEAT_STATUS) != 0)
        })
}

/// Handles a pull when `DYN` is set and the kept answer does not serve it
/// ([`answered`], CR 611.3a): returns `Ok(0)` (leaving
/// `views == 0`, so `pull` reports `Pull::Fresh`) when none of the recorded
/// [`dyn_code`] facets is dirty and `mask` already covers `need`, delegates to
/// [`refresh_closure`] when only non-dynamic views are stale, and otherwise
/// refreshes `ce` first and then the rest of `need`.
#[inline(never)]
pub(super) fn refresh<'a>(
    facts: &Facts<'_>,
    parts: &mut Parts<'a>,
    prog: &dyn Program,
    work: &mut WalkParts<'a>,
    need: u8,
    mask: u32,
    (views, moved): (&mut u8, &mut u8),
) -> Result<u32, DeriveError> {
    let read = (&*parts.ce_orders, &*parts.ce_entries, &*parts.chars);
    if !dirty(&parts.dr, read, facts, prog) {
        if mask & u32::from(need) == u32::from(need) {
            let stamp = answer_stamp(parts.dr.generations, crate::ce::dyn_codes(parts.ce_orders));
            set_view_generation(&mut parts.dr, ANSWERED, stamp);
            return Ok(0);
        }
        let res = refresh_closure(facts, parts, prog, work, need, false, (views, moved))?;
        if *views & ViewId::Ce.bit() == 0 {
            let stamp = answer_stamp(parts.dr.generations, crate::ce::dyn_codes(parts.ce_orders));
            set_view_generation(&mut parts.dr, ANSWERED, stamp);
        }
        return Ok(res);
    }
    let x = ViewId::Ce;
    let i = x as usize;
    let spec = x.spec();
    let now = stamp(&parts.dr, spec);
    let cur = parts.dr.view_generation(i);
    let fresh = parts.dr.fresh() as u8;
    let full = cur == 0 || parts.dr.rebuild_owed(i);
    let take_seat = takeable_fresh(&parts.dr, fresh, x, spec.seat_inputs, true);
    let take_slot = takeable_fresh(&parts.dr, fresh, x, spec.slot_inputs, false);
    let ce_out = super::ce_out_generation(&parts.dr);
    let mut r = Refresh {
        facts,
        parts: &mut *parts,
        prog,
        work: &mut *work,
        full,
        take_seat,
        take_slot,
    };
    let n = match crate::ce::refresh(&mut r) {
        Ok(n) => n,
        Err(e) => {
            // The region may be half written: the next pull rebuilds it.
            parts.dr.owe_rebuild(i);
            return Err(e);
        }
    };
    parts.dr.rebuilt(i);
    set_view_generation(&mut parts.dr, i, sealed(now));
    *views |= x.bit();
    let ce_bumped = super::ce_out_generation(&parts.dr) != ce_out;
    let force_chars =
        crate::ce::changed(parts.ce_orders) || life_dirty(&parts.dr, parts.ce_orders, facts, prog);
    let mut fresh = fresh | x.bit();
    if ce_bumped {
        *moved |= x.bit();
        fresh &= !dependents(i);
    } else if force_chars {
        // Walk-time dynamic condition moved without changing `ce`'s entries:
        // `chars` still re-walks, and bumps `CHARS_OUT` if its output moves.
        fresh &= !ViewId::Chars.bit();
    }
    parts.dr.set_fresh(u32::from(fresh));
    let ce_moved = need & ViewId::Chars.bit() != 0 && force_chars;
    let rest = refresh_closure(facts, parts, prog, work, need, ce_moved, (views, moved))?;
    Ok(n + rest)
}
