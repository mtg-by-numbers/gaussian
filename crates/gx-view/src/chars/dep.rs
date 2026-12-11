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

/// Most scratch copies one trial pass holds on the stack before falling back
/// to [`trial::windowed`].
pub const MAX: usize = 32;

/// Most distinct continuous effects one layer and CDA class orders by
/// dependency (CR 613.8a, 613.3): fits a native `u64` bitmask, giving >5x
/// headroom over observed two-seat games (12 distinct L4 effects across 34
/// parts in #3883).
pub const MAX_GROUPS: usize = 64;

/// Most decoded parts across all effects in one layer and CDA class on the
/// cold dependency path (4 parts/effect average across [`MAX_GROUPS`] effects;
/// covers every entry of an N2 board).
pub const MAX_ENTRIES: usize = 256;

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

/// Groups contiguous entry runs in `entries` by `(effect, layer, flags & CDA)`
/// into `(start, end)` ranges ordered by earliest entry index (CR 613.7, 613.8a).
/// `ce::Builder::sort` orders by `(layer, cda, ts, effect, part)` and all parts
/// of one effect share one timestamp, so each effect's entries form one run;
/// more than [`MAX_GROUPS`] distinct effects is a counted capacity stall.
fn build_groups(entries: &[Entry]) -> Result<([(u16, u16); MAX_GROUPS], usize), DeriveError> {
    let mut groups = [(0u16, 0u16); MAX_GROUPS];
    let mut ng = 0usize;
    let mut last_key: Option<(u16, u8, u8)> = None;
    for (i, e) in entries.iter().enumerate() {
        let key = (e.ce.effect, e.ce.layer, e.ce.flags & ce::flag::CDA);
        if last_key == Some(key)
            && let Some(prev) = groups.get_mut(ng - 1)
        {
            prev.1 = (i + 1) as u16;
            continue;
        }
        debug_assert!(
            !groups.iter().take(ng).any(|&(lo, _)| {
                entries
                    .get(usize::from(lo))
                    .is_some_and(|x| (x.ce.effect, x.ce.layer, x.ce.flags & ce::flag::CDA) == key)
            }),
            "non-contiguous entries for effect {}",
            e.ce.effect
        );
        let Some(slot) = groups.get_mut(ng) else {
            return Err(DeriveError::Capacity(ID));
        };
        *slot = (i as u16, (i + 1) as u16);
        ng += 1;
        last_key = Some(key);
    }
    Ok((groups, ng))
}

/// Evaluates `provider` for two contiguous effect ranges in `entries`, packing
/// into a stack pair buffer only when either range reaches past index [`MAX`].
fn pair_provides(
    w: &Walk<'_, '_>,
    entries: &[Entry],
    (ylo, yhi): (u16, u16),
    (xlo, xhi): (u16, u16),
    provider: Provider,
) -> Result<bool, DeriveError> {
    let (yl, yh, xl, xh) = (
        usize::from(ylo),
        usize::from(yhi),
        usize::from(xlo),
        usize::from(xhi),
    );
    let (ny, nx) = (yh.saturating_sub(yl), xh.saturating_sub(xl));
    if ny == 0 || nx == 0 {
        return Ok(false);
    }
    if yh <= MAX && xh <= MAX {
        let y_mask = ((1u32 << ny) - 1) << yl;
        let x_mask = ((1u32 << nx) - 1) << xl;
        return provider(w, entries, y_mask, x_mask);
    }
    if ny + nx > MAX {
        return Err(DeriveError::Capacity(ID));
    }
    let mut pair = [Entry {
        ce: CeEntry::ZERO,
        part: None,
    }; MAX];
    if let (Some(dst), Some(src)) = (pair.get_mut(..ny), entries.get(yl..yh)) {
        dst.copy_from_slice(src);
    }
    if let (Some(dst), Some(src)) = (pair.get_mut(ny..ny + nx), entries.get(xl..xh)) {
        dst.copy_from_slice(src);
    }
    let y_mask = if ny == MAX {
        u32::MAX
    } else {
        (1u32 << ny) - 1
    };
    let x_mask = (if nx == MAX {
        u32::MAX
    } else {
        (1u32 << nx) - 1
    }) << ny;
    provider(w, pair.get(..ny + nx).unwrap_or(&[]), y_mask, x_mask)
}

/// Applies every part of one effect group `group` in ascending part order,
/// updating `kw_from` once for the group's timestamp on layer 6 (CR 613.7c).
fn apply_group(
    w: &mut Walk<'_, '_>,
    group: &[Entry],
    kw_from: &mut Option<&mut u32>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    if let Some(kf) = kw_from.as_deref_mut()
        && let Some(first) = group.first()
    {
        w.keyword_counters(*kf, first.ce.ts);
        *kf = (*kf).max(first.ce.ts);
    }
    for ep in group {
        w.apply_entry(&ep.ce, mem)?;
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
    if n > MAX_ENTRIES {
        return Err(DeriveError::Capacity(ID));
    }
    let mut buf = [Entry {
        ce: CeEntry::ZERO,
        part: None,
    }; MAX_ENTRIES];
    for (i, slot) in buf.iter_mut().enumerate().take(n) {
        let ce = ce::entry_from_bytes(ents.get(CeEntry::SIZE * (from + i)..).unwrap_or(&[]));
        let part = ce::part_of(w.prog, ce.routine, ce.part);
        *slot = Entry { ce, part };
    }
    let entries = buf.get(..n).unwrap_or(&[]);
    let (groups, ng) = build_groups(entries)?;
    let all = if ng == MAX_GROUPS {
        u64::MAX
    } else {
        (1u64 << ng) - 1
    };
    let mut applied = 0u64;
    let mut first: Option<[u64; MAX_GROUPS]> = None;
    while applied != all {
        let mut waits = [0u64; MAX_GROUPS];
        for gx in 0..ng {
            if applied & (1u64 << gx) != 0 {
                continue;
            }
            let xr = groups.get(gx).copied().unwrap_or((0, 0));
            for gy in 0..ng {
                if gy != gx
                    && applied & (1u64 << gy) == 0
                    && let Some(&yr) = groups.get(gy)
                    && pair_provides(w, entries, yr, xr, provider)?
                    && let Some(wx) = waits.get_mut(gx)
                {
                    *wx |= 1u64 << gy;
                }
            }
        }
        // Engine point (CR 613.8c): the waits are decided once, before the
        // first application, and never reevaluated.
        if gx_state::mutant::on("dependency-waits-once") {
            waits = *first.get_or_insert(waits);
        }
        let chosen = pick(&waits, applied, ng);
        let (lo, hi) = groups.get(chosen).copied().unwrap_or((0, 0));
        apply_group(
            w,
            entries.get(usize::from(lo)..usize::from(hi)).unwrap_or(&[]),
            &mut kw_from,
            mem,
        )?;
        applied |= 1u64 << chosen;
    }
    Ok(())
}

/// Closes `waits` transitively over the unapplied entries in `open`.
fn closure(waits: &[u64; MAX_GROUPS], open: u64, n: usize) -> [u64; MAX_GROUPS] {
    let mut reach = [0u64; MAX_GROUPS];
    for i in 0..n {
        if open & (1u64 << i) != 0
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

fn grow_closure(reach: &mut [u64; MAX_GROUPS], n: usize) -> bool {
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
fn in_sink_scc(reach: &[u64; MAX_GROUPS], i: usize) -> bool {
    let r = reach.get(i).copied().unwrap_or(0);
    let bit = 1u64 << i;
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
fn pick(waits: &[u64; MAX_GROUPS], applied: u64, n: usize) -> usize {
    let all = if n >= MAX_GROUPS {
        u64::MAX
    } else {
        (1u64 << n) - 1
    };
    let open = all & !applied;
    if open == 0 {
        return 0;
    }
    let get = |v: &[u64; MAX_GROUPS], i: usize| v.get(i).copied().unwrap_or(0);
    if !(0..n).any(|i| open & (1u64 << i) != 0 && get(waits, i) & open != 0) {
        return open.trailing_zeros() as usize;
    }
    let reach = closure(waits, open, n);
    (0..n)
        .find(|&i| open & (1u64 << i) != 0 && (get(waits, i) & open == 0 || in_sink_scc(&reach, i)))
        .unwrap_or_else(|| open.trailing_zeros() as usize)
}

#[cfg(test)]
mod tests {
    use super::{CeEntry, Entry, MAX_GROUPS, build_groups, pick};

    #[test]
    fn build_groups_counts_distinct_effects_not_parts() {
        let mut entries = [Entry {
            ce: CeEntry::ZERO,
            part: None,
        }; 36];
        for (i, slot) in entries.iter_mut().enumerate() {
            slot.ce.effect = (i / 3) as u16;
            slot.ce.layer = 5;
        }
        let (groups, ng) = build_groups(&entries).expect("12 effects x 3 parts fits");
        assert_eq!(ng, 12);
        assert_eq!(groups[0], (0, 3));
        assert_eq!(groups[11], (33, 36));
        let mut over = [Entry {
            ce: CeEntry::ZERO,
            part: None,
        }; MAX_GROUPS + 1];
        for (i, slot) in over.iter_mut().enumerate() {
            slot.ce.effect = i as u16;
        }
        assert!(build_groups(&over).is_err());
    }

    #[test]
    fn pick_prefers_earlier_sink_loop_over_newer_independent() {
        let mut waits = [0u64; MAX_GROUPS];
        waits[0] = 1 << 1;
        waits[1] = 1 << 0;
        // 2 is independent; {0, 1} is a sink loop with earliest index 0 < 2.
        assert_eq!(pick(&waits, 0, 3), 0);
        // Once 0 is applied, 1's wait on 0 is closed so 1 is ready before 2.
        assert_eq!(pick(&waits, 1 << 0, 3), 1);
    }

    #[test]
    fn pick_waits_when_loop_transitively_depends_on_independent() {
        let mut waits = [0u64; MAX_GROUPS];
        waits[0] = 1 << 1;
        waits[1] = (1 << 0) | (1 << 2);
        // {0, 1} reaches 2 via 1 -> 2, so {0, 1} is not a sink SCC.
        assert_eq!(pick(&waits, 0, 3), 2);
        // Once 2 is applied, {0, 1} becomes a sink SCC.
        assert_eq!(pick(&waits, 1 << 2, 3), 0);
    }

    #[test]
    fn pick_runs_sink_loop_before_newer_independent_when_earlier_entry_depends_on_loop() {
        let mut waits = [0u64; MAX_GROUPS];
        waits[0] = (1 << 1) | (1 << 2);
        waits[1] = 1 << 2;
        waits[2] = 1 << 1;
        // 0 waits on sink loop {1, 2}; 3 is independent; 1 < 3 so 1 goes first.
        assert_eq!(pick(&waits, 0, 4), 1);
    }
}
