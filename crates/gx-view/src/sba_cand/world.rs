//! The world rule's set (CR 704.5k, 205.4f): every world permanent but the newest.

use super::*;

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

/// Rebuilds the 704.5k set: with two or more world permanents, every one but
/// the one with the greatest timestamp; when that greatest timestamp is
/// shared, every one (the tie). A permanent's timestamp is the one its zone
/// entry gave it, which is when a printed world permanent got the supertype
/// (CR 613.7d). Returns whether the set holds a bit.
pub(super) fn world_set(f: &Facts<'_>, v: &View<'_>, set: &mut [u8]) -> bool {
    set.fill(0);
    let (mut count, mut newest, mut ties) = (0u32, 0u32, 0u32);
    for si in 0..f.slot_high {
        if !is_world(f, v, si) {
            continue;
        }
        let ts = f.slots.get(si).map_or(0, |s| s.timestamp);
        if count == 0 || ts > newest {
            (newest, ties) = (ts, 1);
        } else if ts == newest {
            ties += 1;
        }
        count += 1;
    }
    let lone = count == 1 && gx_state::mutant::on("world-rule-removes-lone");
    if count < 2 && !lone {
        return false;
    }
    let mut any = false;
    for si in 0..f.slot_high {
        if is_world(f, v, si) {
            let ts = f.slots.get(si).map_or(0, |s| s.timestamp);
            let goes = if gx_state::mutant::on("world-rule-keeps-oldest") {
                ts == newest
            } else {
                !gx_state::mutant::on("world-rule-keeps-all") && (ts != newest || ties > 1)
            } || lone;
            put_bit(set, si, goes);
            any |= goes;
        }
    }
    any
}

/// Rebuilds the 704.5k set in the region `sc` and returns `live` with the
/// world bit set to match.
pub(super) fn refresh(
    f: &Facts<'_>,
    v: &View<'_>,
    sc: &mut [u8],
    (lay, live): (Layout, u32),
) -> Result<u32, DeriveError> {
    let set = sc
        .get_mut(lay.obj(obj::WORLD)..lay.obj(obj::WORLD + 1))
        .ok_or(DeriveError::Mismatch)?;
    let any = world_set(f, v, set);
    Ok(live & !(1 << obj::WORLD) | u32::from(any) << obj::WORLD)
}
