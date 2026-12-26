//! Layer dependency order (CR 613.8a, 613.8b, 613.8c).
//!
//! Decodes a layer's run of entries into a stack array ([`MAX`] on the hot
//! path, [`MAX_ENTRIES`] and [`MAX_GROUPS`] on the cold wide path: more is a
//! capacity stall), asks the layer's provider predicate which unapplied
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

use super::{ID, MAX_WORDS, Walk, walk_made};
use crate::ce;
use crate::ce::part::{Op, Part, Program, layer};
use crate::derive::{self, DeriveError};
use gx_state::store::d06_layers::CeEntry;

pub(crate) use colours::{reads as reads_colours, writes as writes_colours};
pub(crate) use control::{filters_by_controller, reads_source_any as reads_control_source};
pub(crate) use keywords::{reads as reads_keywords, writes as writes_keywords};
pub(crate) use pt::{reads as reads_pt, writes as writes_pt};
#[cfg(debug_assertions)]
pub use trial::count as trial_count;
pub(crate) use types::{reads as reads_types, writes as writes_types};

/// Maximum nesting depth when asking whether an `Op::GrantStatic` provides
/// for another effect (CR 613.8a): deeper is a counted capacity stall.
const MAX_GRANT_DEPTH: u8 = 3;

/// Most entries one hot-path layer run orders by dependency, and most scratch
/// copies one trial holds on the stack.
pub const MAX: usize = 32;

/// Most distinct continuous effects one cold wide layer run orders by
/// dependency (CR 613.8a, 613.3): fits a native `u64` bitmask.
pub const MAX_GROUPS: usize = 64;

/// Most decoded parts across all effects in one layer and CDA class on the
/// cold dependency path.
pub const MAX_ENTRIES: usize = 256;

/// One decoded entry of a layer's dependency run. `ce_idx` is the offset into
/// the run's `ce` slice, or `u16::MAX` for a walk-made or probe entry.
#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub(super) ce: CeEntry,
    pub(super) part: Option<Part>,
    ce_idx: u16,
}

impl Entry {
    const ZERO: Self = Self {
        ce: CeEntry::ZERO,
        part: None,
        ce_idx: u16::MAX,
    };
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
    kw_from: &mut u64,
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
    layer(w, (l, true), ents, (from, cda_end), provider, None, mem)?;
    layer(
        w,
        (l, false),
        ents,
        (cda_end, to),
        provider,
        (l == layer::L6).then_some(kw_from),
        mem,
    )?;
    Ok(to)
}

/// Groups contiguous entry runs in `entries` by `(effect, layer, flags & CDA)`
/// into `(start, end)` ranges ordered by each group's earliest entry index
/// (CR 613.7, 613.8a): at most [`MAX_GROUPS`] distinct continuous effects.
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
                    .is_some_and(|g| (g.ce.effect, g.ce.layer, g.ce.flags & ce::flag::CDA) == key)
            }),
            "non-contiguous effect group in layer run: {key:?}"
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

/// Engine point (CR 613.8c): decide waits once before the first application.
#[inline]
fn waits_once() -> bool {
    gx_state::mutant::on("dependency-waits-once")
}

/// Decodes `ce`'s part and resolves any linked or chosen-mark operand from
/// `ce.src`'s live links (CR 607.2a, 607.2d), matching `Walk::apply_entry`.
fn entry_part(w: &Walk<'_, '_>, ce: &CeEntry) -> Option<Part> {
    ce::part_of(w.prog, ce.routine, ce.part)
        .and_then(|p| ce::linked::part_of(w.f, w.prog, ce.src, &p))
        .and_then(|p| super::chosen::part_of(w.f, ce.src, &p))
}

/// Whether layer 6 enters dependency order solely for keyword counters
/// (CR 122.1b, 613.7c, 613.8a): true when some slot in R carries a keyword
/// counter matching a layer-6 scope's (or granted static's) read keywords.
#[cold]
pub(super) fn needs_counter_order(
    w: &mut Walk<'_, '_>,
    ents: &[u8],
    from: usize,
    n_entries: usize,
) -> bool {
    let mut read_kw = 0u64;
    for i in from..n_entries {
        if ce::layer_at(ents, i) > layer::L6 {
            break;
        }
        let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        let Some(p) = entry_part(w, &e) else {
            continue;
        };
        read_kw |= reads_keywords(w.prog, &e, &p);
        if p.op == Op::GrantStatic {
            ce::for_granted_parts(
                w.prog,
                p.arg as u16,
                (layer::L6, layer::L6),
                0,
                &mut |ge, gp| {
                    read_kw |= reads_keywords(w.prog, ge, gp);
                },
            );
        }
    }
    w.next_counter_ts(0, read_kw).is_some()
}

/// Merges open `ce` entries in `ents[from..to]` (skipped when set in `ce_done`)
/// and pending `w.made` entries of `(l, cda)` into `buf` in `ce::key` order.
fn fill(
    w: &Walk<'_, '_>,
    (l, cda): (u8, bool),
    ents: &[u8],
    (from, to): (usize, usize),
    ce_done: &[u32; 8],
    buf: &mut [Entry],
) -> Result<usize, DeriveError> {
    let (mut ci, mut mi, mut out, made) = (from, 0usize, 0usize, w.made.slice());
    loop {
        while ci < to && derive::has(ce_done, ci - from) {
            ci += 1;
        }
        while made
            .get(mi)
            .is_some_and(|e| e.layer < l || (e.layer == l && (e.flags & ce::flag::CDA != 0) != cda))
        {
            mi += 1;
        }
        let ce_next =
            (ci < to).then(|| ce::entry_from_bytes(ents.get(CeEntry::SIZE * ci..).unwrap_or(&[])));
        let wm_next = made.get(mi).copied().filter(|e| e.layer == l);
        let (ce, ce_idx) = match (ce_next, wm_next) {
            (None, None) => return Ok(out),
            (Some(a), Some(b)) if ce::key(&b) < ce::key(&a) => {
                mi += 1;
                (b, u16::MAX)
            }
            (Some(a), _) => {
                ci += 1;
                (a, (ci - 1 - from) as u16)
            }
            (None, Some(b)) => {
                mi += 1;
                (b, u16::MAX)
            }
        };
        *buf.get_mut(out).ok_or(DeriveError::Capacity(ID))? = Entry {
            ce,
            part: entry_part(w, &ce),
            ce_idx,
        };
        out += 1;
    }
}

/// Applies `ents[from..to]` and any pending walk-made entries of `(l, cda)` in
/// dependency order under `provider` (CR 613.8a, 613.8b, 613.8c), keeping all
/// parts of one effect in the same layer and CDA class as a single atomic node.
/// When `kw_from` is `Some`, advances layer-6 keyword counters through the
/// timestamp window as providers (CR 122.1b, 613.7c, 613.8a).
pub(super) fn layer(
    w: &mut Walk<'_, '_>,
    (l, cda): (u8, bool),
    ents: &[u8],
    (from, to): (usize, usize),
    provider: Provider,
    kw_from: Option<&mut u64>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    let n_ce = to - from;
    let n_made = w.made.count_in(l, cda);
    let total = n_ce + n_made;
    if total == 0 {
        return Ok(());
    }
    if n_ce == 1 && n_made == 0 && kw_from.is_none() {
        let ce = ce::entry_from_bytes(ents.get(CeEntry::SIZE * from..).unwrap_or(&[]));
        return w.apply_entry(&ce, mem);
    }
    if total > MAX || (l == layer::L6 && w.made.has_grants()) {
        return layer_wide(w, (l, cda), ents, (from, to), provider, kw_from, mem);
    }
    let mut buf = [Entry::ZERO; MAX];
    solve(
        w,
        (l, cda),
        (ents, (from, to)),
        &mut buf,
        provider,
        kw_from,
        mem,
    )
}

/// Cold dependency-order path for wide or grant-bearing runs (`<= MAX_ENTRIES`
/// entries and up to [`MAX_GROUPS`] distinct continuous effects).
#[cold]
#[inline(never)]
fn layer_wide(
    w: &mut Walk<'_, '_>,
    lc: (u8, bool),
    ents: &[u8],
    range: (usize, usize),
    provider: Provider,
    kw_from: Option<&mut u64>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    if range.1 - range.0 > MAX_ENTRIES {
        return Err(DeriveError::Capacity(ID));
    }
    let mut buf = [Entry::ZERO; MAX_ENTRIES];
    solve(w, lc, (ents, range), &mut buf, provider, kw_from, mem)
}

/// Bitmask of the first `n` group bits (`0..n`).
#[inline]
const fn group_mask(n: usize) -> u64 {
    if n >= MAX_GROUPS {
        u64::MAX
    } else {
        (1u64 << n) - 1
    }
}

/// Per-run immutable context for [`solve`]: decoded entries, atomic effect
/// groups, layer provider, quick filter gate and twin masks.
struct Solver<'a> {
    entries: &'a [Entry],
    groups: &'a [(u16, u16); MAX_GROUPS],
    ng: usize,
    provider: Provider,
    gate: Gate,
    tw: [u64; MAX_GROUPS],
}

impl<'a> Solver<'a> {
    /// Builds the gate and twin masks for one dependency run.
    fn new(
        w: &Walk<'_, '_>,
        entries: &'a [Entry],
        groups: &'a [(u16, u16); MAX_GROUPS],
        ng: usize,
        provider: Provider,
    ) -> Self {
        let gate = Gate::of(w.prog, entries, groups, ng);
        let tw = twins::of(w, ng, |g| {
            let (lo, hi) = groups.get(g).copied().unwrap_or((0, 0));
            entries
                .get(usize::from(lo)..usize::from(hi))
                .unwrap_or(&[])
                .iter()
        });
        Self {
            entries,
            groups,
            ng,
            provider,
            gate,
            tw,
        }
    }

    /// The decoded entries belonging to group `g`.
    fn group(&self, g: usize) -> &'a [Entry] {
        let (lo, hi) = self.groups.get(g).copied().unwrap_or((0, 0));
        self.entries
            .get(usize::from(lo)..usize::from(hi))
            .unwrap_or(&[])
    }

    /// Keyword bits read by any live part of an unapplied group in `open`.
    fn remaining_read_kw(&self, w: &Walk<'_, '_>, open: u64) -> u64 {
        let mut mask = 0u64;
        let mut bits = self.gate.reads & open;
        while bits != 0 {
            let g = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            for e in self.group(g) {
                if let Some(p) = &e.part
                    && w.live(&e.ce)
                {
                    mask |= reads_keywords(w.prog, &e.ce, p);
                }
            }
        }
        mask
    }

    /// Whether group `g` waits on an unapplied keyword counter (stamp `>= from`).
    fn group_waits_counter(&self, w: &Walk<'_, '_>, g: usize, from: u64) -> bool {
        self.gate.reads & (1u64 << g) != 0 && keywords::waits_on_counter(w, self.group(g), from)
    }

    /// Decides which unapplied groups group `gx` waits for over `0..self.ng`:
    /// row `gx` of `waits`, and the same row for its open twins. One test
    /// serves each open twin set of the providers.
    fn fill_waits(
        &self,
        w: &Walk<'_, '_>,
        applied: u64,
        gx: usize,
        waits: &mut [u64; MAX_GROUPS],
    ) -> Result<(), DeriveError> {
        let xr = self.groups.get(gx).copied().unwrap_or((0, 0));
        let mut todo = twins::candidates(self.ng, applied, gx);
        let mut row = 0u64;
        while todo != 0 {
            let (gy, same) = twins::take(&self.tw, &mut todo);
            if let Some(&yr) = self.groups.get(gy)
                && self.gate.may(gy, gx)
                && pair_provides(w, self.entries, yr, xr, self.provider)?
            {
                row |= same;
            }
        }
        twins::spread(&self.tw, (gx, applied), row, |g, m| {
            if let Some(wx) = waits.get_mut(g) {
                *wx = m;
            }
        });
        Ok(())
    }
    /// Computes static and counter wait masks for one round of [`solve`]:
    /// checks `earliest` first and fills the remaining open groups only when
    /// `earliest` waits (or reference/mutant mode requires all rows).
    fn round_waits(
        &self,
        w: &Walk<'_, '_>,
        applied: u64,
        earliest: usize,
        kw_cursor: Option<u64>,
        has_counter: bool,
    ) -> Result<([u64; MAX_GROUPS], u64), DeriveError> {
        let mut waits = [0u64; MAX_GROUPS];
        self.fill_waits(w, applied, earliest, &mut waits)?;
        let counter_from = kw_cursor.filter(|_| has_counter);
        let mut c_waits = 0u64;
        if let Some(kf) = counter_from
            && self.group_waits_counter(w, earliest, kf)
        {
            c_waits |= 1u64 << earliest;
        }
        let earliest_waits = waits.get(earliest).is_some_and(|&m| m != 0) || c_waits != 0;
        if refmode::on() || waits_once() || earliest_waits {
            for gx in (earliest + 1)..self.ng {
                if twins::leads(&self.tw, gx, earliest, applied) {
                    self.fill_waits(w, applied, gx, &mut waits)?;
                }
                if let Some(kf) = counter_from
                    && applied & (1u64 << gx) == 0
                    && self.group_waits_counter(w, gx, kf)
                {
                    c_waits |= 1u64 << gx;
                }
            }
        }
        Ok((waits, c_waits))
    }

    /// Least unapplied keyword counter timestamp on R whose keyword some live
    /// unapplied group in `open` reads.
    fn next_counter(&self, w: &mut Walk<'_, '_>, open: u64, kw_cursor: Option<u64>) -> Option<u32> {
        let kf = kw_cursor?;
        if self.gate.reads & open == 0 {
            return None;
        }
        let rem_kw = self.remaining_read_kw(w, open);
        w.next_counter_ts(kf, rem_kw)
    }

    /// Applies every part of group `chosen`, retiring its entries from `ce_done`
    /// or `w.made` and advancing `kw_from` up to its timestamp (CR 613.7c).
    fn apply_chosen(
        &self,
        w: &mut Walk<'_, '_>,
        chosen: usize,
        kw_from: &mut Option<&mut u64>,
        ce_done: &mut [u32; 8],
        mem: &mut [u32],
    ) -> Result<(), DeriveError> {
        let group = self.group(chosen);
        if let Some(kf) = kw_from.as_deref_mut()
            && let Some(first) = group.first()
            && u64::from(first.ce.ts) > *kf
        {
            w.keyword_counters(*kf, u64::from(first.ce.ts));
            *kf = u64::from(first.ce.ts);
        }
        for ep in group {
            if ep.ce_idx != u16::MAX {
                derive::put(ce_done, usize::from(ep.ce_idx), true);
            } else {
                w.made.remove(&ep.ce);
            }
        }
        for ep in group {
            w.apply_entry(&ep.ce, mem)?;
        }
        Ok(())
    }
}

/// Refills and runs [`solve_pass`] until every entry of `(lc, range)` and any
/// walk-made entries created during the layer have applied (CR 613.8a-c).
fn solve(
    w: &mut Walk<'_, '_>,
    lc: (u8, bool),
    (ents, range): (&[u8], (usize, usize)),
    buf: &mut [Entry],
    provider: Provider,
    mut kw_from: Option<&mut u64>,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    let mut ce_done = [0u32; 8];
    loop {
        let seen = w.made.changes;
        let n = fill(w, lc, ents, range, &ce_done, buf)?;
        if n == 0 {
            return Ok(());
        }
        let entries = buf.get(..n).unwrap_or(&[]);
        let (groups, ng) = build_groups(entries)?;
        let st = (&mut kw_from, &mut ce_done, seen);
        if solve_pass(w, entries, &groups, ng, provider, st, mem)? {
            return Ok(());
        }
    }
}

/// Orders and applies `entries` in dependency order (CR 613.8a-c): one loop
/// for 1 to [`MAX_ENTRIES`] entries and up to [`MAX_GROUPS`] distinct effects,
/// returning `Ok(false)` when `w.made.changes` moved so [`solve`] refills.
fn solve_pass(
    w: &mut Walk<'_, '_>,
    entries: &[Entry],
    groups: &[(u16, u16); MAX_GROUPS],
    ng: usize,
    provider: Provider,
    (kw_from, ce_done, seen): (&mut Option<&mut u64>, &mut [u32; 8], u16),
    mem: &mut [u32],
) -> Result<bool, DeriveError> {
    let s = Solver::new(w, entries, groups, ng, provider);
    let all = group_mask(ng);
    let mut applied = 0u64;
    let mut first: Option<[u64; MAX_GROUPS]> = None;
    while applied != all {
        let open = all & !applied;
        let earliest = open.trailing_zeros() as usize;
        let kf = kw_from.as_deref().copied();
        let next_c = s.next_counter(w, open, kf);
        let (mut waits, c_waits) = s.round_waits(w, applied, earliest, kf, next_c.is_some())?;
        if waits_once() {
            waits = *first.get_or_insert(waits);
        }
        let picked = pick(&waits, c_waits, applied, ng);
        if let Some(chosen) = picked
            && next_c.is_none_or(|c| s.group(chosen).first().is_none_or(|e| e.ce.ts <= c))
        {
            refmode::round(entries.len() > MAX, chosen != earliest);
            s.apply_chosen(w, chosen, kw_from, ce_done, mem)?;
            applied |= 1u64 << chosen;
            if w.made.changes != seen {
                return Ok(false);
            }
        } else if let (Some(c), Some(kf)) = (next_c, kw_from.as_deref_mut()) {
            let hi = u64::from(c) + 1;
            w.keyword_counters(*kf, hi);
            *kf = (*kf).max(hi);
        }
    }
    Ok(w.made.changes == seen)
}

/// What the entries of one layer run can do to each other at most, a bit per
/// group, read once from their parts and scopes. Layer 6 alone: the other
/// layers' runs are short, and their gate lets every pair through.
struct Gate {
    removes: u64,
    writes: u64,
    reads: u64,
}

impl Gate {
    fn of(prog: &dyn Program, entries: &[Entry], groups: &[(u16, u16)], ng: usize) -> Self {
        let mut g = Self {
            removes: 0,
            writes: 0,
            reads: 0,
        };
        if entries.first().is_none_or(|e| e.ce.layer != layer::L6) {
            g.removes = u64::MAX;
            return g;
        }
        for (gi, &(lo, hi)) in groups.iter().take(ng).enumerate() {
            for e in entries.get(usize::from(lo)..usize::from(hi)).unwrap_or(&[]) {
                let Some(p) = &e.part else { continue };
                let (mut rem, mut wr) = (p.op == Op::RemoveAll, writes_keywords(p) != 0);
                if p.op == Op::GrantStatic {
                    ce::for_granted_parts(
                        prog,
                        p.arg as u16,
                        (layer::L6, layer::L6),
                        0,
                        &mut |_, gp| {
                            rem |= gp.op == Op::RemoveAll;
                            wr |= writes_keywords(gp) != 0;
                        },
                    );
                }
                g.removes |= u64::from(rem) << gi;
                g.writes |= u64::from(wr) << gi;
                g.reads |= u64::from(reads_keywords(prog, &e.ce, p) != 0) << gi;
            }
        }
        g
    }

    /// Whether group `gy` can possibly provide group `gx`: `gy` removes
    /// abilities, or `gy` writes keywords and `gx` reads them.
    fn may(&self, gy: usize, gx: usize) -> bool {
        let yb = 1u64 << gy;
        let xb = 1u64 << gx;
        self.removes & yb != 0 || (self.writes & yb != 0 && self.reads & xb != 0)
    }
}

/// Whether layer-6 `Op::GrantStatic` entry `ey` provides for `xs` through the
/// entries it would grant on each object it reaches (CR 613.8a), recursing up
/// to [`MAX_GRANT_DEPTH`] levels deep on nested grants.
#[cold]
#[inline(never)]
fn grant_provides(
    w: &Walk<'_, '_>,
    ey: &Entry,
    xs: &[Entry],
    provider: Provider,
    depth: u8,
) -> Result<bool, DeriveError> {
    if depth >= MAX_GRANT_DEPTH {
        return Err(DeriveError::Capacity(ID));
    }
    let Some(py) = ey.part.filter(|_| w.live(&ey.ce)) else {
        return Ok(false);
    };
    let fixed = derive::has(w.started, ey.ce.effect as usize)
        .then(|| w.fixed_set(ey.ce.effect))
        .flatten();
    let mut mbuf = [0u32; MAX_WORDS];
    let mem = mbuf.get_mut(..w.words).ok_or(DeriveError::Mismatch)?;
    w.members(&ey.ce, &py, fixed, mem);
    for o in derive::members(mem) {
        if grant_slot_provides(w, (o, py.arg as u16, ey.ce.ts), xs, provider, depth)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Asks `provider` whether granting `spec` on one slot provides for `xs`.
fn grant_slot_provides(
    w: &Walk<'_, '_>,
    spec: (usize, u16, u32),
    xs: &[Entry],
    provider: Provider,
    depth: u8,
) -> Result<bool, DeriveError> {
    let (mut pair, mut nested, mut nm, mut nn) = ([Entry::ZERO; MAX], [Entry::ZERO; MAX], 0, 0);
    walk_made::grant_entries(
        w.f,
        w.prog,
        spec,
        false,
        || Ok(u16::MAX),
        |ce, p| {
            if p.layer != layer::L6 {
                return Ok(());
            }
            let e = Entry {
                ce,
                part: entry_part(w, &ce),
                ce_idx: u16::MAX,
            };
            let (dst, n) = if e.part.is_some_and(|rp| rp.op == Op::GrantStatic) {
                (nested.get_mut(nn), &mut nn)
            } else {
                (pair.get_mut(nm), &mut nm)
            };
            *dst.ok_or(DeriveError::Capacity(ID))? = e;
            *n += 1;
            Ok(())
        },
    )?;
    if nm > 0 && !xs.is_empty() {
        let nx = xs.len();
        if nm + nx > MAX {
            return Err(DeriveError::Capacity(ID));
        }
        if let Some(dst) = pair.get_mut(nm..nm + nx) {
            dst.copy_from_slice(xs);
        }
        let (ym, xm) = ((1u32 << nm) - 1, ((1u32 << nx) - 1) << nm);
        if provider(w, pair.get(..nm + nx).unwrap_or(&[]), ym, xm)? {
            return Ok(true);
        }
    }
    for n_entry in nested.iter().take(nn) {
        if grant_provides(w, n_entry, xs, provider, depth + 1)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Evaluates `provider` for two contiguous effect ranges, also asking through
/// any layer-6 `Op::GrantStatic` part in `y`.
fn pair_provides(
    w: &Walk<'_, '_>,
    entries: &[Entry],
    yr: (u16, u16),
    xr: (u16, u16),
    provider: Provider,
) -> Result<bool, DeriveError> {
    if pair_direct(w, entries, yr, xr, provider)? {
        return Ok(true);
    }
    let (yl, yh, xl, xh) = (
        usize::from(yr.0),
        usize::from(yr.1),
        usize::from(xr.0),
        usize::from(xr.1),
    );
    if entries.get(yl).is_none_or(|e| e.ce.layer != layer::L6) {
        return Ok(false);
    }
    let xs = entries.get(xl..xh).unwrap_or(&[]);
    for ey in entries.get(yl..yh).unwrap_or(&[]) {
        if ey.part.is_some_and(|p| p.op == Op::GrantStatic)
            && grant_provides(w, ey, xs, provider, 0)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Evaluates `provider` directly for two contiguous effect ranges.
fn pair_direct(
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
    let mut pair = [Entry::ZERO; MAX];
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

/// Closes `waits` transitively over the unapplied entries in `open`.
fn closure(waits: &[u64; MAX_GROUPS], open: u64, n: usize) -> [u64; MAX_GROUPS] {
    let mut reach = [0u64; MAX_GROUPS];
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

/// The earliest ready unapplied entry: either independent (`waits[i] & open == 0`
/// and no unapplied keyword counter wait) or a member of a sink dependency loop
/// whose members wait on no unapplied counter (CR 613.8a, 613.8b, 613.7).
fn pick(waits: &[u64; MAX_GROUPS], counter_waits: u64, applied: u64, n: usize) -> Option<usize> {
    let open = group_mask(n) & !applied;
    if open == 0 {
        return None;
    }
    let get = |v: &[u64; MAX_GROUPS], i: usize| v.get(i).copied().unwrap_or(0);
    if counter_waits & open == 0
        && !(0..n).any(|i| open & (1 << i) != 0 && get(waits, i) & open != 0)
    {
        return Some(open.trailing_zeros() as usize);
    }
    let reach = closure(waits, open, n);
    let free = |i: usize| {
        open & (1 << i) != 0 && get(waits, i) & open == 0 && counter_waits & (1 << i) == 0
    };
    let ready = |i: usize| {
        free(i)
            || (open & (1 << i) != 0
                && in_sink_scc(&reach, i)
                && get(&reach, i) & counter_waits == 0)
    };
    // Engine point (CR 613.8b): with no free entry, a loop applies newest first.
    if gx_state::mutant::on("loop-newest-first")
        && !(0..n).any(free)
        && let Some(i) = (0..n).rev().find(|&i| ready(i))
    {
        return Some(i);
    }
    (0..n).find(|&i| ready(i))
}

#[cfg(test)]
mod tests;
