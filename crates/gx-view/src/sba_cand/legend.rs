//! The legend rule's groups (CR 704.5j): which permanents share a name and controller.

use super::*;
use gx_prog::table::name::{each, shares};

/// A legend group key of slot `si`: (name, controller) for a legendary
/// permanent the checks see (CR 704.5j), else `None`. Every object on the
/// battlefield is a permanent (CR 110.1); a nameless one shares a name
/// with nothing (CR 201.2a; F17). The name is the word of all
/// its names; [`same_legend`] compares two keys.
pub fn legend_key(f: &Facts<'_>, v: &View<'_>, si: usize) -> Option<(u32, u8)> {
    let s = f.slots.get(si)?;
    if !on_battlefield(f, s) {
        return None;
    }
    let e = chars::get(v, si)?;
    let legend = supertypes(&e) & ty::LEGENDARY != 0
        && e.name != 0
        && !legend_unread()
        && !token_unread(f, si);
    legend.then_some((e.name, e.controller()))
}

/// Whether two legend keys are of one group: one controller and a name in common (CR 704.5j, 201.2a).
#[inline]
pub fn same_legend(a: (u32, u8), b: (u32, u8)) -> bool {
    a.1 == b.1
        && (shares(a.0, b.0) && !(gx_state::mutant::on("legends-need-every-name") && a.0 != b.0))
}

/// Engine point (CR 704.5j): wrong, no permanent is legendary to the legend rule.
#[inline(always)]
fn legend_unread() -> bool {
    gx_state::mutant::on("legend-rule-unread")
}

/// Engine point (CR 111.9): wrong, a legendary token is not legendary to the
/// legend rule.
#[inline(always)]
fn token_unread(f: &Facts<'_>, si: usize) -> bool {
    gx_state::mutant::on("legendary-token-unread")
        && f.slots
            .get(si)
            .is_some_and(|s| s.status & status::TOKEN != 0)
}

#[cfg(debug_assertions)]
static PROBES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Slots asked for a legend or world group since process start; compiled only
/// under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn group_probes() -> usize {
    PROBES.load(core::sync::atomic::Ordering::Relaxed)
}

/// Records one group probe for the debug probe-count tests.
#[inline(always)]
pub(super) fn bump_probe() {
    #[cfg(debug_assertions)]
    PROBES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

/// Slot `si`'s legend key and whether it is a world permanent, from an
/// already-decoded `ChEntry` (no second 56-byte decode).
#[inline]
pub(super) fn group_probe_with(
    f: &Facts<'_>,
    si: usize,
    e: Option<&gx_state::store::d06_layers::ChEntry>,
) -> (Option<(u32, u8)>, bool) {
    bump_probe();
    let Some(e) = e else {
        return (None, false);
    };
    let st = supertypes(e);
    let key = (st & ty::LEGENDARY != 0 && e.name != 0 && !legend_unread() && !token_unread(f, si))
        .then_some((e.name, e.controller()));
    (key, st & ty::WORLD != 0 && !world::ignored())
}

/// Slot `si`'s legend key and whether it is a world permanent, from one
/// `chars` read and one supertype byte (the group checks of 704.5j and 704.5k).
pub(super) fn group_probe(f: &Facts<'_>, v: &View<'_>, si: usize) -> (Option<(u32, u8)>, bool) {
    let on = f.slots.get(si).is_some_and(|s| on_battlefield(f, s));
    let e = on.then(|| chars::get(v, si)).flatten();
    group_probe_with(f, si, e.as_ref())
}

/// The 704.5j legend groups (09-legend-group): rebuilt from the slots when a
/// re-tested slot is legendary now or was in a group of two or more. Returns
/// the slot set's members through `set`. A full table is a capacity stall
/// (09 "Failure modes"). Returns whether a world permanent was seen on the way
/// (704.5k), so a full refresh pays no second pass over `chars` for it.
///
/// The group table is the count's working space and is zero again on return:
/// an incremental refresh skips this rebuild when a legend alone in its group
/// leaves (no other slot's membership moves), so an entry kept between
/// refreshes would hold a departed legend that a rebuild from zero does not
/// (09 "Invariants and verify"; issue 6460).
pub(super) fn legend_groups(
    f: &Facts<'_>,
    v: &View<'_>,
    groups: &mut [u8],
    set: &mut [u8],
) -> Result<bool, DeriveError> {
    groups.fill(0);
    let mut used = 0usize;
    let got = count_groups(f, v, groups, set, &mut used);
    if let Some(t) = groups.get_mut(..4 * used) {
        t.fill(0);
    }
    got
}

/// [`legend_groups`] over a zeroed table; `used` counts the entries it wrote.
fn count_groups(
    f: &Facts<'_>,
    v: &View<'_>,
    groups: &mut [u8],
    set: &mut [u8],
    used: &mut usize,
) -> Result<bool, DeriveError> {
    let mut world = false;
    let field = Field::of(f);
    let cap = groups.len() / 4;
    let mut has_dup = false;
    for si in field.slots() {
        let (key, is_world) = group_probe(f, v, si);
        world |= is_world;
        let Some((names, ctl)) = key else {
            continue;
        };
        // An object is counted under each name it has (CR 201.2a).
        for name in each(names).into_iter().filter(|&n| n != 0) {
            let short = (name as u16, ctl);
            let at = (0..*used).find(|&g| group_key(groups, g) == Some(short));
            let g = match at {
                Some(g) => g,
                None if *used < cap => {
                    *used += 1;
                    *used - 1
                }
                None => return Err(DeriveError::Capacity(ViewId::SbaCand)),
            };
            if let Some([n0, n1, c, k]) = groups.get_mut(4 * g..4 * g + 4) {
                let next = k.saturating_add(1);
                has_dup |= next >= 2;
                [*n0, *n1, *c, *k] = [name as u8, (name >> 8) as u8, ctl, next];
            }
        }
    }
    if !has_dup {
        return Ok(world);
    }
    for si in field.slots() {
        let Some(key) = legend_key(f, v, si) else {
            continue;
        };
        let twice = |name: u32| {
            let short = Some((name as u16, key.1));
            (0..*used).any(|g| {
                group_key(groups, g) == short && groups.get(4 * g + 3).is_some_and(|&n| n >= 2)
            })
        };
        let of_key = |y| legend_key(f, v, y).is_some_and(|k| same_legend(k, key));
        let many =
            each(key.0).into_iter().any(twice) && field.slots().any(|y| y != si && of_key(y));
        if many {
            put_bit(set, si, true);
        }
    }
    Ok(world)
}

pub(super) fn group_key(groups: &[u8], g: usize) -> Option<(u16, u8)> {
    match groups.get(4 * g..4 * g + 4)? {
        &[n0, n1, c, _] => Some((u16::from_le_bytes([n0, n1]), c)),
        _ => None,
    }
}

/// Whether slot `si`'s bit is set in the 704.5j set as the last rebuild left
/// it: it was in a group of two or more, so a re-test of it may free its
/// partners and owes a rebuild (09 "Refresh"). `put_slot` never writes the
/// set, so this is the pre-refresh bit for the whole refresh.
#[inline]
pub(super) fn was_in_group(sc: &[u8], lay: Layout, si: usize) -> bool {
    sc.get(lay.obj(obj::LEGEND) + si / 8)
        .is_some_and(|&b| b & (1 << (si % 8)) != 0)
}
