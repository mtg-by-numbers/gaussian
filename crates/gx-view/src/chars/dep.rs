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
mod control;
mod pt;
pub(super) mod trial;
mod types;

use super::{ID, Walk};
use crate::ce;
use crate::ce::part::{Part, layer};
use crate::derive::DeriveError;
use gx_state::store::d06_layers::CeEntry;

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

/// Provider predicate: whether unapplied entry `y` must apply before `x`
/// (CR 613.8a).
pub(super) type Provider = fn(&Walk<'_, '_>, &Entry, &Entry) -> Result<bool, DeriveError>;

/// Header bits that gate dependency ordering in `walk_layers`.
pub(super) const MASK: u32 = ce::head::special::CONTROL_REACHED
    | ce::head::special::TYPES_REACHED
    | ce::head::special::ABILITY_REACHED
    | ce::head::special::PT_REACHED;

/// Bitmask of layer codes (`1 << l`) that enter dependency ordering given
/// `ce`'s special bits (computed once before `walk_layers`'s loop).
#[inline]
pub(super) const fn layers(special: u32) -> u16 {
    ((special & ce::head::special::CONTROL_REACHED != 0) as u16) << layer::L2
        | ((special & ce::head::special::TYPES_REACHED != 0) as u16) << layer::L4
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
    from: usize,
    n_entries: usize,
    kw_from: &mut u32,
) -> Result<usize, DeriveError> {
    let mut to = from;
    while to < n_entries && ce::layer_at(ents, to) <= l {
        to += 1;
    }
    if to - from > MAX {
        return Err(DeriveError::Capacity(ID));
    }
    let provider: Provider = match l {
        layer::L2 => control::provides,
        layer::L4 => types::provides,
        layer::L6 => abilities::provides,
        layer::L7A..=layer::L7D => pt::provides,
        _ => return Err(DeriveError::NotBuilt(ID)),
    };
    // Entries are sorted with CDAs before non-CDAs (CR 613.3); a CDA and a
    // non-CDA never depend on each other (613.8a), so each half orders alone.
    let mut cda_end = from;
    while cda_end < to && ce::scope_flags_at(ents, cda_end).1 & ce::flag::CDA != 0 {
        cda_end += 1;
    }
    layer(w, ents, from, cda_end, provider, None)?;
    layer(
        w,
        ents,
        cda_end,
        to,
        provider,
        (l == layer::L6).then_some(kw_from),
    )?;
    Ok(to)
}

/// Applies `ents[from..to]` in dependency order under `provider` (CR 613.8a,
/// 613.8b, 613.8c). When `kw_from` is `Some`, advances layer-6 keyword
/// counters up to each applied entry's timestamp (CR 613.7c).
pub(super) fn layer(
    w: &mut Walk<'_, '_>,
    ents: &[u8],
    from: usize,
    to: usize,
    provider: Provider,
    mut kw_from: Option<&mut u32>,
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
    let all = if n == MAX { u32::MAX } else { (1u32 << n) - 1 };
    let mut applied = 0u32;
    while applied != all {
        let mut waits = [0u32; MAX];
        for x in 0..n {
            if applied & (1 << x) != 0 {
                continue;
            }
            let Some(ex) = buf.get(x) else {
                continue;
            };
            for y in 0..n {
                if y != x
                    && applied & (1 << y) == 0
                    && let Some(ey) = buf.get(y)
                    && provider(w, ey, ex)?
                    && let Some(wx) = waits.get_mut(x)
                {
                    *wx |= 1 << y;
                }
            }
        }
        let pick = pick(&waits, applied, n);
        if let Some(ep) = buf.get(pick) {
            if let Some(kf) = kw_from.as_deref_mut() {
                w.keyword_counters(*kf, ep.ce.ts);
                *kf = (*kf).max(ep.ce.ts);
            }
            w.apply_entry(&ep.ce)?;
        }
        applied |= 1 << pick;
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
