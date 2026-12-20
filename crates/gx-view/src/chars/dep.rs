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
pub mod refmode;
pub(super) mod trial;
mod twins;
mod types;

use super::{ID, Walk};
use crate::ce;
use crate::ce::part::{Op, Part, Program, layer};
use crate::derive::DeriveError;
use gx_state::store::d06_layers::CeEntry;

pub(crate) use colours::{reads as reads_colours, writes as writes_colours};
pub(crate) use keywords::{reads as reads_keywords, writes as writes_keywords};
pub(crate) use pt::{reads as reads_pt, writes as writes_pt};
#[cfg(debug_assertions)]
pub use trial::count as trial_count;
pub(crate) use types::{reads as reads_types, writes as writes_types};

/// Most entries one hot-path layer run orders by dependency, and most scratch
/// copies one trial holds on the stack.
pub const MAX: usize = 32;

/// Most distinct continuous effects one cold wide layer run orders by
/// dependency (CR 613.8a, 613.3): fits a native `u64` bitmask.
pub const MAX_GROUPS: usize = 64;

/// Most decoded parts across all effects in one layer and CDA class on the
/// cold dependency path.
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

/// Engine point (CR 613.8c): decide waits once before the first application.
#[inline]
fn waits_once() -> bool {
    gx_state::mutant::on("dependency-waits-once")
}

/// Applies a single entry directly without allocating a stack buffer.
fn apply_one(
    w: &mut Walk<'_, '_>,
    ents: &[u8],
    from: usize,
    kw_from: Option<&mut u32>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    let ce = ce::entry_from_bytes(ents.get(CeEntry::SIZE * from..).unwrap_or(&[]));
    if let Some(kf) = kw_from {
        w.keyword_counters(*kf, ce.ts);
        *kf = (*kf).max(ce.ts);
    }
    w.apply_entry(&ce, mem)
}

/// Decodes `ce`'s part and resolves any linked or chosen-mark operand from
/// `ce.src`'s live links (CR 607.2a, 607.2d), matching `Walk::apply_entry`.
fn entry_part(w: &Walk<'_, '_>, ce: &CeEntry) -> Option<Part> {
    ce::part_of(w.prog, ce.routine, ce.part)
        .and_then(|p| ce::linked::part_of(w.f, w.prog, ce.src, &p))
        .and_then(|p| super::chosen::part_of(w.f, ce.src, &p))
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
    if n == 1 {
        return apply_one(w, ents, from, kw_from, mem);
    }
    if n > MAX {
        return layer_wide(w, ents, (from, to), provider, kw_from, mem);
    }
    let mut buf = [Entry {
        ce: CeEntry::ZERO,
        part: None,
    }; MAX];
    for (i, slot) in buf.iter_mut().enumerate().take(n) {
        let ce = ce::entry_from_bytes(ents.get(CeEntry::SIZE * (from + i)..).unwrap_or(&[]));
        let part = entry_part(w, &ce);
        *slot = Entry { ce, part };
    }
    let (groups, ng) = build_groups(&buf, n);
    let entries = buf.get(..n).unwrap_or(&[]);
    let all = if ng == MAX {
        u32::MAX
    } else {
        (1u32 << ng) - 1
    };
    let gate = Gate::of(w.prog, entries);
    let tw = twins::of(w, ng, |g| {
        twins::picked(entries, groups.get(g).copied().unwrap_or(0))
    });
    let mut applied = 0u32;
    let mut first: Option<[u32; MAX]> = None;
    while applied != all {
        // The earliest open group is the pick when it waits for nothing,
        // whatever the later ones wait for (CR 613.7, 613.8a): their pairs are
        // tried only when it waits.
        let earliest = (!applied).trailing_zeros() as usize;
        let mut waits = [0u32; MAX];
        fill_waits(
            w,
            entries,
            &groups,
            (ng, applied),
            (provider, &gate, &tw),
            (earliest, &mut waits),
        )?;
        if refmode::on() || waits_once() || waits.get(earliest).is_some_and(|&m| m != 0) {
            for gx in (earliest + 1)..ng {
                if twins::leads(&tw, gx, earliest, u64::from(applied)) {
                    fill_waits(
                        w,
                        entries,
                        &groups,
                        (ng, applied),
                        (provider, &gate, &tw),
                        (gx, &mut waits),
                    )?;
                }
            }
        }
        if waits_once() {
            waits = *first.get_or_insert(waits);
        }
        let chosen = pick(&waits, applied, ng);
        refmode::round(false, chosen != earliest);
        let mask = groups.get(chosen).copied().unwrap_or(0);
        apply_group(w, &buf, mask, &mut kw_from, mem)?;
        applied |= 1 << chosen;
    }
    Ok(())
}

/// What the entries of one layer run can do to each other at most, a bit per
/// entry, read once from their parts and scopes. Layer 6 alone: the other
/// layers' runs are short, and their gate lets every pair through.
struct Gate {
    /// Takes abilities away, so it can end the effect another entry comes from.
    removes: u32,
    /// Gives or takes a keyword.
    writes: u32,
    /// Applies to objects by their keywords.
    reads: u32,
}

impl Gate {
    fn of(prog: &dyn Program, entries: &[Entry]) -> Self {
        let mut g = Self {
            removes: 0,
            writes: 0,
            reads: 0,
        };
        if entries.first().is_none_or(|e| e.ce.layer != layer::L6) {
            g.removes = u32::MAX;
            return g;
        }
        for (i, e) in entries.iter().enumerate() {
            let Some(p) = &e.part else { continue };
            g.removes |= u32::from(p.op == Op::RemoveAll) << i;
            g.writes |= u32::from(writes_keywords(p) != 0) << i;
            g.reads |= u32::from(reads_keywords(prog, &e.ce, p) != 0) << i;
        }
        g
    }

    /// Whether group `y_mask` can be a provider of group `x_mask` at all (CR
    /// 613.8a). No is exact: [`abilities::provides`] needs a `RemoveAll` in
    /// `y`, and [`keywords::provides`] a keyword that `y` writes and `x`
    /// reads. Both facts are the parts' own, so no application changes them.
    fn may(&self, y_mask: u32, x_mask: u32) -> bool {
        y_mask & self.removes != 0 || (y_mask & self.writes != 0 && x_mask & self.reads != 0)
    }
}

/// Decides which unapplied groups group `gx` waits for, for the hot `u32`
/// layer pass: row `gx` of `waits`, and the same row for its open twins. One
/// test serves each open twin set of the providers.
fn fill_waits(
    w: &Walk<'_, '_>,
    entries: &[Entry],
    groups: &[u32; MAX],
    (ng, applied): (usize, u32),
    (provider, gate, tw): (Provider, &Gate, &[u64; MAX_GROUPS]),
    (gx, waits): (usize, &mut [u32; MAX]),
) -> Result<(), DeriveError> {
    let x_mask = groups.get(gx).copied().unwrap_or(0);
    let applied = u64::from(applied);
    let mut todo = twins::candidates(ng, applied, gx);
    let mut row = 0u64;
    while todo != 0 {
        let (gy, same) = twins::take(tw, &mut todo);
        if let Some(&y_mask) = groups.get(gy)
            && gate.may(y_mask, x_mask)
            && provider(w, entries, y_mask, x_mask)?
        {
            row |= same;
        }
    }
    twins::spread(tw, (gx, applied), row, |g, m| {
        if let Some(wx) = waits.get_mut(g) {
            *wx = m as u32;
        }
    });
    Ok(())
}

/// Groups contiguous entry runs in `entries` into `(start, end)` ranges for
/// the cold wide dependency path (`MAX < n <= MAX_ENTRIES`, at most
/// [`MAX_GROUPS`] distinct continuous effects).
#[cold]
fn build_groups_wide(entries: &[Entry]) -> Result<([(u16, u16); MAX_GROUPS], usize), DeriveError> {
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
        let Some(slot) = groups.get_mut(ng) else {
            return Err(DeriveError::Capacity(ID));
        };
        *slot = (i as u16, (i + 1) as u16);
        ng += 1;
        last_key = Some(key);
    }
    Ok((groups, ng))
}

/// Evaluates `provider` for two contiguous effect ranges on the cold path.
#[cold]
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
        return provider(
            w,
            entries,
            ((1u32 << ny) - 1) << yl,
            ((1u32 << nx) - 1) << xl,
        );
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
    let ym = if ny == MAX {
        u32::MAX
    } else {
        (1u32 << ny) - 1
    };
    let xm = (if nx == MAX {
        u32::MAX
    } else {
        (1u32 << nx) - 1
    }) << ny;
    provider(w, pair.get(..ny + nx).unwrap_or(&[]), ym, xm)
}

/// Cold `u64` transitive closure for [`pick_wide`].
#[cold]
fn closure_wide(waits: &[u64; MAX_GROUPS], open: u64, n: usize) -> [u64; MAX_GROUPS] {
    let mut reach = [0u64; MAX_GROUPS];
    for i in 0..n {
        if open & (1u64 << i) != 0
            && let (Some(&w), Some(r)) = (waits.get(i), reach.get_mut(i))
        {
            *r = w & open;
        }
    }
    for _ in 0..n {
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
        if !grew {
            break;
        }
    }
    reach
}

/// Whether `i` is in a sink SCC of `reach` (cold `u64` path).
#[cold]
fn in_sink_scc_wide(reach: &[u64; MAX_GROUPS], i: usize) -> bool {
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

/// Cold `u64` equivalent of [`pick`] for [`layer_wide`].
#[cold]
fn pick_wide(waits: &[u64; MAX_GROUPS], applied: u64, n: usize) -> usize {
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
    let reach = closure_wide(waits, open, n);
    (0..n)
        .find(|&i| {
            open & (1u64 << i) != 0 && (get(waits, i) & open == 0 || in_sink_scc_wide(&reach, i))
        })
        .unwrap_or_else(|| open.trailing_zeros() as usize)
}

/// Fills the row of group `gx` over `0..ng` (and that of its open twins) for
/// the cold wide `u64` layer pass; one test serves each open twin set.
#[cold]
fn fill_waits_wide(
    w: &Walk<'_, '_>,
    entries: &[Entry],
    groups: &[(u16, u16); MAX_GROUPS],
    (ng, applied): (usize, u64),
    (provider, tw): (Provider, &[u64; MAX_GROUPS]),
    (gx, waits): (usize, &mut [u64; MAX_GROUPS]),
) -> Result<(), DeriveError> {
    let xr = groups.get(gx).copied().unwrap_or((0, 0));
    let mut todo = twins::candidates(ng, applied, gx);
    let mut row = 0u64;
    while todo != 0 {
        let (gy, same) = twins::take(tw, &mut todo);
        if let Some(&yr) = groups.get(gy)
            && pair_provides(w, entries, yr, xr, provider)?
        {
            row |= same;
        }
    }
    twins::spread(tw, (gx, applied), row, |g, m| {
        if let Some(wx) = waits.get_mut(g) {
            *wx = m;
        }
    });
    Ok(())
}

/// Cold dependency-order path for `MAX < n <= MAX_ENTRIES` entries and up to
/// [`MAX_GROUPS`] distinct continuous effects.
#[cold]
#[inline(never)]
fn layer_wide(
    w: &mut Walk<'_, '_>,
    ents: &[u8],
    (from, to): (usize, usize),
    provider: Provider,
    mut kw_from: Option<&mut u32>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    let n = to - from;
    if n > MAX_ENTRIES {
        return Err(DeriveError::Capacity(ID));
    }
    let mut buf = [Entry {
        ce: CeEntry::ZERO,
        part: None,
    }; MAX_ENTRIES];
    for (i, slot) in buf.iter_mut().enumerate().take(n) {
        let ce = ce::entry_from_bytes(ents.get(CeEntry::SIZE * (from + i)..).unwrap_or(&[]));
        let part = entry_part(w, &ce);
        *slot = Entry { ce, part };
    }
    let entries = buf.get(..n).unwrap_or(&[]);
    let (groups, ng) = build_groups_wide(entries)?;
    let all = if ng == MAX_GROUPS {
        u64::MAX
    } else {
        (1u64 << ng) - 1
    };
    let tw = twins::of(w, ng, |g| {
        let (lo, hi) = groups.get(g).copied().unwrap_or((0, 0));
        entries
            .get(usize::from(lo)..usize::from(hi))
            .unwrap_or(&[])
            .iter()
    });
    let mut applied = 0u64;
    let mut first: Option<[u64; MAX_GROUPS]> = None;
    while applied != all {
        // As in [`layer`]: the earliest open group is the pick when it waits
        // for nothing, whatever the later ones wait for (CR 613.7, 613.8a).
        let earliest = (!applied).trailing_zeros() as usize;
        let mut waits = [0u64; MAX_GROUPS];
        let args = (ng, applied);
        let by = (provider, &tw);
        fill_waits_wide(w, entries, &groups, args, by, (earliest, &mut waits))?;
        if refmode::on() || waits_once() || waits.get(earliest).is_some_and(|&m| m != 0) {
            for gx in (earliest + 1)..ng {
                if twins::leads(&tw, gx, earliest, applied) {
                    fill_waits_wide(w, entries, &groups, args, by, (gx, &mut waits))?;
                }
            }
        }
        if waits_once() {
            waits = *first.get_or_insert(waits);
        }
        let chosen = pick_wide(&waits, applied, ng);
        refmode::round(true, chosen != earliest);
        let (lo, hi) = groups.get(chosen).copied().unwrap_or((0, 0));
        let group = entries.get(usize::from(lo)..usize::from(hi)).unwrap_or(&[]);
        if let Some(kf) = kw_from.as_deref_mut()
            && let Some(first_e) = group.first()
        {
            w.keyword_counters(*kf, first_e.ce.ts);
            *kf = (*kf).max(first_e.ce.ts);
        }
        for ep in group {
            w.apply_entry(&ep.ce, mem)?;
        }
        applied |= 1u64 << chosen;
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
    let free = |i: usize| open & (1 << i) != 0 && get(waits, i) & open == 0;
    let ready = |i: usize| free(i) || (open & (1 << i) != 0 && in_sink_scc(&reach, i));
    // Engine point (CR 613.8b): with no free entry, a loop applies newest first.
    if gx_state::mutant::on("loop-newest-first")
        && !(0..n).any(free)
        && let Some(i) = (0..n).rev().find(|&i| ready(i))
    {
        return i;
    }
    (0..n)
        .find(|&i| ready(i))
        .unwrap_or_else(|| open.trailing_zeros() as usize)
}

#[cfg(test)]
mod tests;
