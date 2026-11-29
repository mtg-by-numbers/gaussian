//! The legend rule's groups (CR 704.5j): which permanents share a name and controller.

use super::*;

/// A legend group key of slot `si`: (name, controller) for a legendary
/// permanent the checks see (CR 704.5j), else `None`. Every object on the
/// battlefield is a permanent (CR 110.1); a nameless one shares a name
/// with nothing (CR 201.2a; F17); the name is the whole id.
pub fn legend_key(f: &Facts<'_>, v: &View<'_>, si: usize) -> Option<(u32, u8)> {
    let s = f.slots.get(si)?;
    if !on_battlefield(f, s) {
        return None;
    }
    let e = chars::get(v, si)?;
    let legend = supertypes(&e) & ty::LEGENDARY != 0 && e.name != 0;
    legend.then_some((e.name, e.controller()))
}

/// The 704.5j legend groups (09-legend-group): rebuilt from the slots on
/// every refresh. Returns the slot set's members through `set`. A full table
/// is a capacity stall (09 "Failure modes").
pub(super) fn legend_groups(
    f: &Facts<'_>,
    v: &View<'_>,
    groups: &mut [u8],
    set: &mut [u8],
) -> Result<(), DeriveError> {
    groups.fill(0);
    let cap = groups.len() / 4;
    let mut used = 0usize;
    for si in 0..f.slot_high {
        let Some((name, ctl)) = legend_key(f, v, si) else {
            continue;
        };
        // The table holds the name's low 16 bits (09-legend-group); a
        // group of two is confirmed by the whole key below (F17).
        let short = (name as u16, ctl);
        let at = (0..used).find(|&g| group_key(groups, g) == Some(short));
        let g = match at {
            Some(g) => g,
            None if used < cap => {
                used += 1;
                used - 1
            }
            None => return Err(DeriveError::Capacity(ViewId::SbaCand)),
        };
        if let Some([n0, n1, c, k]) = groups.get_mut(4 * g..4 * g + 4) {
            [*n0, *n1, *c, *k] = [name as u8, (name >> 8) as u8, ctl, k.saturating_add(1)];
        }
    }
    for si in 0..f.slot_high {
        let Some(key) = legend_key(f, v, si) else {
            continue;
        };
        let short = (key.0 as u16, key.1);
        let many = (0..used).any(|g| {
            group_key(groups, g) == Some(short) && groups.get(4 * g + 3).is_some_and(|&n| n >= 2)
        }) && (0..f.slot_high).any(|y| y != si && legend_key(f, v, y) == Some(key));
        put_bit(set, si, many);
    }
    Ok(())
}

pub(super) fn group_key(groups: &[u8], g: usize) -> Option<(u16, u8)> {
    match groups.get(4 * g..4 * g + 4)? {
        &[n0, n1, c, _] => Some((u16::from_le_bytes([n0, n1]), c)),
        _ => None,
    }
}
