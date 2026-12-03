//! `derive`'s pull for a program with a dynamic static condition (CR 611.3a,
//! `Program::has_dynamic_static_conds`, recorded in `ce`'s header by its
//! build, `ce::head::special::DYNAMIC`): such a condition reads a store facet
//! `ce`'s stamp does not (`TAPPED`, the source's tapped status; a seat's
//! `LIFE`), so a tap or a life change leaves `ce` fresh by its stamp while its
//! entries are out of date. The pull never takes the fast path for it
//! ([`super::DYN`]) and refreshes `ce` first, whatever its stamp says; `ce`'s quiet test rebuilds when any slot or seat is dirty in
//! what a dynamic condition reads, before `chars` (refreshed after `ce`)
//! takes those dirty bits, and `refresh_closure` does not skip `chars`
//! while `ce`'s entries changed (a `LIFE` change moves no stamp, so the
//! entries' reach is what tells `chars` to re-walk). A program with no
//! dynamic condition never comes here.

use super::{
    DeriveError, Facts, Parts, Program, Refresh, ViewId, WalkParts, dependents, refresh_closure,
    sealed, set_view_generation, stamp, takeable_fresh,
};

/// Refreshes `ce` (its quiet test decides whether it rebuilds), marks its
/// dependents stale in the fresh mask, then refreshes the rest of `need` as
/// [`refresh_closure`] does. Returns the entries re-tested.
#[cold]
#[inline(never)]
pub(super) fn refresh(
    facts: &Facts<'_>,
    parts: &mut Parts<'_>,
    prog: &dyn Program,
    work: WalkParts<'_>,
    need: u8,
    (views, moved): (&mut u8, &mut u8),
) -> Result<u32, DeriveError> {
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
    let ce_moved = need & ViewId::Chars.bit() != 0 && crate::ce::changed(parts.ce_orders);
    let rest = refresh_closure(facts, parts, prog, work, need, ce_moved, (views, moved))?;
    Ok(n + rest)
}
