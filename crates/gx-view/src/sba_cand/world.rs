//! The world rule's set (CR 704.5k, 205.4f): every world permanent but the newest.

use super::*;
use crate::ce::{self, part::Op};
use gx_state::event::emit::ce_scope;

/// Whether slot `si` is a world permanent the checks see (CR 205.4f, 110.1).
pub(super) fn is_world(f: &Facts<'_>, v: &View<'_>, si: usize) -> bool {
    let Some(s) = f.slots.get(si) else {
        return false;
    };
    on_battlefield(f, s)
        && !ignored()
        && chars::get(v, si).is_some_and(|e| supertypes(&e) & ty::WORLD != 0)
}

/// The engine point that makes every check blind to the world supertype.
pub(super) fn ignored() -> bool {
    gx_state::mutant::on("world-supertype-ignored")
}

/// The earliest timestamp of a continuous-effect record that adds the world
/// supertype and reaches slot `si` (CR 613.1d, 613.7), if one does. A record
/// reaches the slot through its locked set or its one object (CR 611.2c).
fn grant_ts(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, si: usize) -> Option<u32> {
    let stride = v.s / 32;
    ce::entries(v)
        .filter(|e| e.record != ce::NO_RECORD && e.layer == ce::part::layer::L4)
        .filter(|e| {
            ce::part_of(prog, e.routine, e.part)
                .is_some_and(|p| p.op == Op::AddTypes && (p.arg >> 16) as u8 & ty::WORLD != 0)
        })
        .filter(|e| match ce_scope::set(e.scope) {
            Some(k) => f
                .locked
                .get(k * stride..(k + 1) * stride)
                .is_some_and(|w| crate::derive::has(w, si)),
            None => e.scope != ce_scope::NONE && f.resolve(e.scope) == Some(si),
        })
        .map(|e| e.ts)
        .min()
}

/// When slot `si` became a world permanent, as a timestamp. A permanent whose
/// face has the supertype has had it since it entered; one that gained it from
/// an effect has had it since that effect's record was made, or since it
/// entered when that was later (CR 704.5k, 613.7).
fn world_since(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, si: usize) -> u32 {
    let entered = f.slots.get(si).map_or(0, |s| s.timestamp);
    if chars::base::printed_supertypes(f, prog, si) & ty::WORLD != 0
        || gx_state::mutant::on("world-granted-ranks-by-entry")
    {
        return entered;
    }
    grant_ts(f, v, prog, si).map_or(entered, |t| t.max(entered))
}

/// Rebuilds the 704.5k set: with two or more world permanents, every one but
/// the one that has been a world permanent the shortest time; when that is
/// shared, every one (the tie). A printed world permanent has been one since
/// its zone entry, and one that gained the supertype from an effect since
/// that effect's timestamp ([`world_since`]). Returns whether the set holds a
/// bit.
pub(super) fn world_set(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, set: &mut [u8]) -> bool {
    set.fill(0);
    let field = Field::of(f);
    let count = field.slots().filter(|&si| is_world(f, v, si)).count();
    let lone = count == 1 && gx_state::mutant::on("world-rule-removes-lone");
    if count < 2 && !lone {
        return false;
    }
    let (mut newest, mut ties) = (0u32, 0u32);
    for si in field.slots().filter(|&si| is_world(f, v, si)) {
        let ts = world_since(f, v, prog, si);
        if ties == 0 || ts > newest {
            (newest, ties) = (ts, 1);
        } else if ts == newest {
            ties += 1;
        }
    }
    let mut any = false;
    for si in field.slots().filter(|&si| is_world(f, v, si)) {
        let ts = world_since(f, v, prog, si);
        let goes = if gx_state::mutant::on("world-rule-keeps-oldest") {
            ts == newest
        } else {
            !gx_state::mutant::on("world-rule-keeps-all") && (ts != newest || ties > 1)
        } || lone;
        put_bit(set, si, goes);
        any |= goes;
    }
    any
}

/// Rebuilds the 704.5k set in the region `sc` and returns `live` with the
/// world bit set to match.
pub(super) fn refresh(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    sc: &mut [u8],
    (lay, live): (Layout, u32),
) -> Result<u32, DeriveError> {
    let set = sc
        .get_mut(lay.obj(obj::WORLD)..lay.obj(obj::WORLD + 1))
        .ok_or(DeriveError::Mismatch)?;
    let any = world_set(f, v, prog, set);
    Ok(live & !(1 << obj::WORLD) | u32::from(any) << obj::WORLD)
}
