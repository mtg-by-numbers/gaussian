//! `derive`'s pull for a board with a dynamic static condition (CR 611.3a,
//! recorded in `ce`'s header by its build, `ce::head::DYN_CODES` and
//! `ce::head::special::DYNAMIC`): a dynamic condition may read a store facet
//! `ce`'s stamp does not (`TAPPED` for `SOURCE_UNTAPPED`, `COMBAT` for
//! `SOURCE_ATTACKING`, seat `TURN` for `DURING_YOUR_TURN`, seat `LIFE` for `LIFE_AT_LEAST`, and seat `LIFE` plus
//! the seat facts for `LIFE_OVER_START`).
//! The fresh mask carries [`DYN`] only when the last `ce`
//! build actually saw a live-zone dynamic static, and [`dirty`] maps the
//! recorded condition codes to the store facets they read so `pull` still
//! returns [`super::Pull::Fresh`] when none of those facets is dirty.

use super::{
    BUILT, Buffer, DeriveError, Facts, Parts, Program, Refresh, ViewId, WalkParts, closure,
    dependents, refresh_closure, sealed, set_view_generation, stamp, takeable_fresh,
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

/// Whether a pull of `v` would do nothing by the fresh mask alone: one word
/// load and a test (the first test of [`super::pull`], [`DYN`] included).
pub fn fresh_by_mask<D: Buffer + ?Sized>(d: &D, v: ViewId) -> bool {
    let need = closure(v);
    let mask = d.fresh_mask();
    need & !BUILT == 0 && mask & u32::from(need) == u32::from(need) && !is_active(need, mask)
}

/// Maps `ce`'s recorded dynamic condition codes ([`dyn_code`]) to
/// `(slot_facets, seat_facets, always_refresh)` (CR 611.3a).
pub(super) const fn facets(codes: u8) -> (FacetSet, FacetSet, bool) {
    if codes & dyn_code::OTHER != 0 {
        return (0, 0, true);
    }
    let mut slot = 0;
    let mut seat = 0;
    if codes & dyn_code::SOURCE_UNTAPPED != 0 {
        slot |= facet::TAPPED;
    }
    if codes & dyn_code::SOURCE_ATTACKING != 0 {
        slot |= facet::COMBAT;
    }
    if codes & dyn_code::CONTROLS_COMMANDER != 0 {
        slot |= facet::CONTROLLER | facet::DESIGNATION | facet::ZONE | facet::PHASING;
    }
    if codes & dyn_code::CONTROLS_AT_LEAST != 0 {
        slot |= facet::ZONE | facet::CONTROLLER | facet::PHASING | facet::CHARS_BASE | facet::CE;
    }
    if codes & dyn_code::LIFE_AT_LEAST != 0 {
        seat |= facet::LIFE;
    }
    if codes & dyn_code::LIFE_OVER_START != 0 {
        seat |= facet::LIFE | facet::DESIGNATION;
    }
    if codes & dyn_code::DURING_YOUR_TURN != 0 {
        seat |= facet::TURN;
    }
    (slot, seat, false)
}

/// Whether any facet read by a dynamic static condition recorded in the last
/// `ce` build is currently dirty in `dr` (CR 611.3a).
#[cold]
#[inline(never)]
pub(crate) fn dirty(dr: &DerivedRegions<'_>, ce_orders: &[u8], n_seats: usize) -> bool {
    let codes = crate::ce::dyn_codes(ce_orders);
    if codes == 0 {
        return false;
    }
    let (slot_f, seat_f, always) = facets(codes);
    if always {
        return true;
    }
    if slot_f != 0 && super::any_dirty(dr, slot_f, |_| true) {
        return true;
    }
    seat_f != 0 && (0..n_seats).any(|s| dr.dirty_seat(s) & seat_f != 0)
}

/// Whether `LIFE_AT_LEAST` or `LIFE_OVER_START` is recorded and some seat's
/// `LIFE` facet is dirty, or `DURING_YOUR_TURN` is recorded and some seat's
/// `TURN` facet is (CR 611.3a, 119.1, 102.1): `chars` does not stamp those, so
/// `refresh_closure` must still re-walk `chars`.
fn life_dirty(dr: &DerivedRegions<'_>, ce_orders: &[u8], n_seats: usize) -> bool {
    let codes = crate::ce::dyn_codes(ce_orders);
    let life = codes & (dyn_code::LIFE_AT_LEAST | dyn_code::LIFE_OVER_START) != 0;
    let turn = codes & dyn_code::DURING_YOUR_TURN != 0;
    (life || turn)
        && (0..n_seats).any(|s| {
            let d = dr.dirty_seat(s);
            (life && d & facet::LIFE != 0) || (turn && d & facet::TURN != 0)
        })
}

/// Handles a pull when `DYN` is set (CR 611.3a): returns `Ok(0)` (leaving
/// `views == 0`, so `pull` reports `Pull::Fresh`) when none of the recorded
/// [`dyn_code`] facets is dirty and `mask` already covers `need`, delegates to
/// [`refresh_closure`] when only non-dynamic views are stale, and otherwise
/// refreshes `ce` first and then the rest of `need`.
#[cold]
#[inline(never)]
pub(super) fn refresh(
    facts: &Facts<'_>,
    parts: &mut Parts<'_>,
    prog: &dyn Program,
    work: WalkParts<'_>,
    need: u8,
    mask: u32,
    (views, moved): (&mut u8, &mut u8),
) -> Result<u32, DeriveError> {
    if !dirty(&parts.dr, parts.ce_orders, parts.n) {
        if mask & u32::from(need) == u32::from(need) {
            return Ok(0);
        }
        return refresh_closure(facts, parts, prog, work, need, false, (views, moved));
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
    let mut wp = WalkParts {
        walk: &mut *work.walk,
        started: &mut *work.started,
        sets: &mut *work.sets,
        grants: &mut *work.grants,
    };
    let mut r = Refresh {
        facts,
        parts: &mut *parts,
        prog,
        work: &mut wp,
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
    *moved |= x.bit();
    let fresh = (fresh | x.bit()) & !dependents(i);
    parts.dr.set_fresh(u32::from(fresh));
    let ce_moved = need & ViewId::Chars.bit() != 0
        && (crate::ce::changed(parts.ce_orders) || life_dirty(&parts.dr, parts.ce_orders, facts.n));
    let rest = refresh_closure(facts, parts, prog, work, need, ce_moved, (views, moved))?;
    Ok(n + rest)
}
