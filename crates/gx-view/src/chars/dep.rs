//! Layer dependency order (CR 613.8a, 613.8b, 613.8c).
//!
//! Decodes a layer's run of entries into a stack array (at most [`MAX`]: more
//! is a capacity stall), asks the layer's provider predicate which unapplied
//! entries each entry waits for (613.8a), and applies the earliest ready entry
//! — either one with no unapplied provider or one on a sink dependency loop,
//! whose own waits are ignored (613.8b). After each application the waits are
//! decided again from the walk as it now stands (613.8c). CDAs and non-CDAs
//! never depend on each other (613.8a) and CDAs always go first (613.3).
//! Nothing allocates.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Dependency order").

mod abilities;
mod colours;
mod control;
mod keywords;
mod pt;
pub(super) mod trial;
mod types;

use super::{ID, Walk};
use crate::ce;
use crate::ce::part::{Part, layer};
use crate::derive::DeriveError;
use gx_state::store::d06_layers::CeEntry;

pub(crate) use colours::{reads as reads_colours, writes as writes_colours};
pub(crate) use keywords::{reads as reads_keywords, writes as writes_keywords};
pub(crate) use pt::{reads as reads_pt, writes as writes_pt};
#[cfg(debug_assertions)]
pub use trial::count as trial_count;
pub(crate) use types::{reads as reads_types, writes as writes_types};

/// Most entries one layer run orders by dependency, and most scratch copies
/// one trial holds on the stack.
pub const MAX: usize = 32;

/// One decoded entry of a layer's dependency run.
#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub(super) ce: CeEntry,
    pub(super) part: Option<Part>,
}

/// Provider predicate: whether unapplied effect group `y_mask` must apply
/// before unapplied effect group `x_mask` (CR 613.8a).
pub(super) type Provider = fn(&Walk<'_, '_>, &[Entry], u32, u32) -> Result<bool, DeriveError>;

/// Whether any part in `y_mask` provides any part in `x_mask` under `f`.
fn any_pair(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    x_mask: u32,
    f: fn(&Walk<'_, '_>, &Entry, &Entry) -> Result<bool, DeriveError>,
) -> Result<bool, DeriveError> {
    let mut ym = y_mask;
    while ym != 0 {
        let yi = ym.trailing_zeros() as usize;
        ym &= ym - 1;
        let Some(ey) = buf.get(yi) else {
            continue;
        };
        let mut xm = x_mask;
        while xm != 0 {
            let xi = xm.trailing_zeros() as usize;
            xm &= xm - 1;
            if let Some(ex) = buf.get(xi)
                && f(w, ey, ex)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn control_group(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    x_mask: u32,
) -> Result<bool, DeriveError> {
    any_pair(w, buf, y_mask, x_mask, control::provides)
}

fn abilities_group(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    x_mask: u32,
) -> Result<bool, DeriveError> {
    Ok(any_pair(w, buf, y_mask, x_mask, abilities::provides)?
        || keywords::provides(w, buf, y_mask, x_mask)?)
}

/// Header bits that gate dependency ordering in `walk_layers`.
pub(super) const MASK: u32 = ce::head::special::CONTROL_REACHED
    | ce::head::special::TYPES_REACHED
    | ce::head::special::COLOUR_REACHED
    | ce::head::special::ABILITY_REACHED
    | ce::head::special::PT_REACHED;

/// Bitmask of layer codes (`1 << l`) that enter dependency ordering given
/// `ce`'s special bits (computed once before `walk_layers`'s loop).
#[inline]
pub(super) const fn layers(special: u32) -> u16 {
    ((special & ce::head::special::CONTROL_REACHED != 0) as u16) << layer::L2
        | ((special & ce::head::special::TYPES_REACHED != 0) as u16) << layer::L4
        | ((special & ce::head::special::COLOUR_REACHED != 0) as u16) << layer::L5
        | ((special & ce::head::special::ABILITY_REACHED != 0) as u16) << layer::L6
        | (((special & ce::head::special::PT_REACHED != 0) as u16) * 0xF) << layer::L7A
}

/// Applies the entries of layer `l` starting at `from` in dependency order,
/// keeping CDAs before non-CDAs (CR 613.3, 613.8a); returns the index after
/// the run. In layer 6, `kw_from` advances through each non-CDA entry's own
/// timestamp for keyword counters (CR 613.7c).
#[cold]
#[inline(never)]
pub(super) fn order(
    w: &mut Walk<'_, '_>,
    l: u8,
    ents: &[u8],
    (from, n_entries): (usize, usize),
    kw_from: &mut u32,
    mem: &mut [u32],
) -> Result<usize, DeriveError> {
    let mut to = from;
    while to < n_entries && ce::layer_at(ents, to) <= l {
        to += 1;
    }
    if to - from > MAX {
        return Err(DeriveError::Capacity(ID));
    }
    let provider: Provider = match l {
        layer::L2 => control_group,
        layer::L4 => types::provides,
        layer::L5 => colours::provides,
        layer::L6 => abilities_group,
        layer::L7A..=layer::L7D => pt::provides,
        _ => return Err(DeriveError::NotBuilt(ID)),
    };
    // Entries are sorted with CDAs before non-CDAs (CR 613.3); a CDA and a
    // non-CDA never depend on each other (613.8a), so each half orders alone.
    let mut cda_end = from;
    while cda_end < to && ce::scope_flags_at(ents, cda_end).1 & ce::flag::CDA != 0 {
        cda_end += 1;
    }
    layer(w, ents, (from, cda_end), provider, None, mem)?;
    layer(
        w,
        ents,
        (cda_end, to),
        provider,
        (l == layer::L6).then_some(kw_from),
        mem,
    )?;
    Ok(to)
}

/// Groups entry indices `0..n` by `(effect, layer, flags & CDA)` into atomic
/// effect bitmasks ordered by each group's earliest entry index (CR 613.7, 613.8a).
fn build_groups(buf: &[Entry; MAX], n: usize) -> ([u32; MAX], usize) {
    let mut groups = [0u32; MAX];
    let mut keys = [(0u16, 0u8, 0u8); MAX];
    let mut ng = 0;
    for (i, e) in buf.iter().enumerate().take(n) {
        let key = (e.ce.effect, e.ce.layer, e.ce.flags & ce::flag::CDA);
        let g = keys
            .iter()
            .take(ng)
            .position(|&k| k == key)
            .unwrap_or_else(|| {
                let idx = ng;
                if let Some(slot) = keys.get_mut(idx) {
                    *slot = key;
                }
                ng += 1;
                idx
            });
        if let Some(mask) = groups.get_mut(g) {
            *mask |= 1u32 << i;
        }
    }
    (groups, ng)
}

/// Applies every part of one effect group `mask` in ascending part order,
/// updating `kw_from` once for the group's timestamp on layer 6 (CR 613.7c).
fn apply_group(
    w: &mut Walk<'_, '_>,
    buf: &[Entry; MAX],
    mut mask: u32,
    kw_from: &mut Option<&mut u32>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    if let Some(kf) = kw_from.as_deref_mut()
        && mask != 0
        && let Some(first) = buf.get(mask.trailing_zeros() as usize)
    {
        w.keyword_counters(*kf, first.ce.ts);
        *kf = (*kf).max(first.ce.ts);
    }
    while mask != 0 {
        let i = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        if let Some(ep) = buf.get(i) {
            w.apply_entry(&ep.ce, mem)?;
        }
    }
    Ok(())
}

/// Applies `ents[from..to]` in dependency order under `provider` (CR 613.8a,
/// 613.8b, 613.8c), keeping all parts of one effect in the same layer and CDA
/// class as a single atomic node. When `kw_from` is `Some`, advances layer-6
/// keyword counters up to each applied group's timestamp (CR 613.7c).
pub(super) fn layer(
    w: &mut Walk<'_, '_>,
    ents: &[u8],
    (from, to): (usize, usize),
    provider: Provider,
    mut kw_from: Option<&mut u32>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    let n = to - from;
    if n == 0 {
        return Ok(());
    }
    if n > MAX {
        return Err(DeriveError::Capacity(ID));
    }
    let mut buf = [Entry {
        ce: CeEntry::ZERO,
        part: None,
    }; MAX];
    for (i, slot) in buf.iter_mut().enumerate().take(n) {
        let ce = ce::entry_from_bytes(ents.get(CeEntry::SIZE * (from + i)..).unwrap_or(&[]));
        let part = ce::part_of(w.prog, ce.routine, ce.part);
        *slot = Entry { ce, part };
    }
    let (groups, ng) = build_groups(&buf, n);
    let entries = buf.get(..n).unwrap_or(&[]);
    let all = if ng == MAX {
        u32::MAX
    } else {
        (1u32 << ng) - 1
    };
    let mut applied = 0u32;
    let mut first: Option<[u32; MAX]> = None;
    while applied != all {
        let mut waits = [0u32; MAX];
        for gx in 0..ng {
            if applied & (1 << gx) != 0 {
                continue;
            }
            let x_mask = groups.get(gx).copied().unwrap_or(0);
            for gy in 0..ng {
                if gy != gx
                    && applied & (1 << gy) == 0
                    && let Some(&y_mask) = groups.get(gy)
                    && provider(w, entries, y_mask, x_mask)?
                    && let Some(wx) = waits.get_mut(gx)
                {
                    *wx |= 1 << gy;
                }
            }
        }
        // Engine point (CR 613.8c): the waits are decided once, before the
        // first application, and never reevaluated.
        if gx_state::mutant::on("dependency-waits-once") {
            waits = *first.get_or_insert(waits);
        }
        let chosen = pick(&waits, applied, ng);
        let mask = groups.get(chosen).copied().unwrap_or(0);
        apply_group(w, &buf, mask, &mut kw_from, mem)?;
        applied |= 1 << chosen;
    }
    Ok(())
}

/// Closes `waits` transitively over the unapplied entries in `open`.
fn closure(waits: &[u32; MAX], open: u32, n: usize) -> [u32; MAX] {
    let mut reach = [0u32; MAX];
    for i in 0..n {
        if open & (1 << i) != 0
            && let (Some(&w), Some(r)) = (waits.get(i), reach.get_mut(i))
        {
            *r = w & open;
        }
    }
    for _ in 0..n {
        if !grow_closure(&mut reach, n) {
            break;
        }
    }
    reach
}

fn grow_closure(reach: &mut [u32; MAX], n: usize) -> bool {
    let mut grew = false;
    for i in 0..n {
        let mut r = reach.get(i).copied().unwrap_or(0);
        let mut bits = r;
        while bits != 0 {
            let j = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            r |= reach.get(j).copied().unwrap_or(0);
        }
        if let Some(slot) = reach.get_mut(i)
            && r != *slot
        {
            *slot = r;
            grew = true;
        }
    }
    grew
}

/// Whether `i` belongs to a sink SCC of the waits graph (a dependency loop
/// whose members depend on no open entry outside the loop).
fn in_sink_scc(reach: &[u32; MAX], i: usize) -> bool {
    let r = reach.get(i).copied().unwrap_or(0);
    let bit = 1u32 << i;
    if r & bit == 0 {
        return false;
    }
    let mut bits = r;
    while bits != 0 {
        let j = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        if reach.get(j).copied().unwrap_or(0) & bit == 0 {
            return false;
        }
    }
    true
}

/// The earliest ready unapplied entry: either independent (`waits[i] & open == 0`)
/// or a member of a sink dependency loop (CR 613.8a, 613.8b, 613.7).
fn pick(waits: &[u32; MAX], applied: u32, n: usize) -> usize {
    let all = if n >= MAX { u32::MAX } else { (1u32 << n) - 1 };
    let open = all & !applied;
    if open == 0 {
        return 0;
    }
    let get = |v: &[u32; MAX], i: usize| v.get(i).copied().unwrap_or(0);
    if !(0..n).any(|i| open & (1 << i) != 0 && get(waits, i) & open != 0) {
        return open.trailing_zeros() as usize;
    }
    let reach = closure(waits, open, n);
    (0..n)
        .find(|&i| open & (1 << i) != 0 && (get(waits, i) & open == 0 || in_sink_scc(&reach, i)))
        .unwrap_or_else(|| open.trailing_zeros() as usize)
}

#[cfg(test)]
mod tests {
    use super::{MAX, pick};

    #[test]
    fn pick_prefers_earlier_sink_loop_over_newer_independent() {
        let mut waits = [0u32; MAX];
        waits[0] = 1 << 1;
        waits[1] = 1 << 0;
        // 2 is independent; {0, 1} is a sink loop with earliest index 0 < 2.
        assert_eq!(pick(&waits, 0, 3), 0);
        // Once 0 is applied, 1's wait on 0 is closed so 1 is ready before 2.
        assert_eq!(pick(&waits, 1 << 0, 3), 1);
    }

    #[test]
    fn pick_waits_when_loop_transitively_depends_on_independent() {
        let mut waits = [0u32; MAX];
        waits[0] = 1 << 1;
        waits[1] = (1 << 0) | (1 << 2);
        // {0, 1} reaches 2 via 1 -> 2, so {0, 1} is not a sink SCC.
        assert_eq!(pick(&waits, 0, 3), 2);
        // Once 2 is applied, {0, 1} becomes a sink SCC.
        assert_eq!(pick(&waits, 1 << 2, 3), 0);
    }

    #[test]
    fn pick_runs_sink_loop_before_newer_independent_when_earlier_entry_depends_on_loop() {
        let mut waits = [0u32; MAX];
        waits[0] = (1 << 1) | (1 << 2);
        waits[1] = 1 << 2;
        waits[2] = 1 << 1;
        // 0 waits on sink loop {1, 2}; 3 is independent; 1 < 3 so 1 goes first.
        assert_eq!(pick(&waits, 0, 4), 1);
    }
}
