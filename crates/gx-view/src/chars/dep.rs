//! Layer 2 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.1b).
//!
//! A control Aura's static reads "you" from its source's controller as the
//! layers stand when it applies ([`super::effect_controller`]). When another
//! control entry of layer 2 can change who controls that source, the static
//! depends on it (613.8a): it waits until that entry applies, whatever the
//! timestamps. The walk calls [`layer2`] only when `ce`'s header says some
//! control entry's source can be reached by another (`CONTROL_REACHED`), so
//! a game with no such pair keeps the plain timestamp loop.
//!
//! The run is at most [`MAX`] entries: more is a capacity stall. After each
//! application the providers are decided again from the walk as it now
//! stands (613.8c); when no entry is ready the remaining ones wait on each
//! other in loops, and the earliest entry on a loop applies, its own waits
//! ignored (613.8b). Nothing allocates.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{ID, Walk, effect_controller};
use crate::ce::part::{Op, Part, layer};
use crate::ce::{self, NO_RECORD};
use crate::derive::{self, DeriveError, seat_bit};
use gx_state::store::d06_layers::CeEntry;

/// Most layer-2 entries one walk orders by dependency.
pub const MAX: usize = 32;

/// Applies the layer-2 entries of `ents` from `from` (the run of entries
/// at layer 2 or below that the plain loop would take) in dependency order;
/// returns the index after the run.
pub(super) fn layer2(
    w: &mut Walk<'_, '_>,
    ents: &[u8],
    from: usize,
    n_entries: usize,
) -> Result<usize, DeriveError> {
    let mut to = from;
    while to < n_entries && ce::layer_at(ents, to) <= layer::L2 {
        to += 1;
    }
    let n = to - from;
    if n > MAX {
        return Err(DeriveError::Capacity(ID));
    }
    let entry =
        |i: usize| ce::entry_from_bytes(ents.get(CeEntry::SIZE * (from + i)..).unwrap_or(&[]));
    let mut parts = [None::<Part>; MAX];
    for (i, p) in parts.iter_mut().enumerate().take(n) {
        let e = entry(i);
        *p = ce::part_of(w.prog, e.routine, e.part);
    }
    let all = if n == MAX { u32::MAX } else { (1u32 << n) - 1 };
    let mut applied = 0u32;
    while applied != all {
        let mut waits = [0u32; MAX];
        for x in 0..n {
            if applied & (1 << x) != 0 {
                continue;
            }
            let ex = entry(x);
            for y in 0..n {
                if y != x
                    && applied & (1 << y) == 0
                    && provides(w, &entry(y), at(&parts, y), &ex, at(&parts, x))
                    && let Some(wx) = waits.get_mut(x)
                {
                    *wx |= 1 << y;
                }
            }
        }
        let pick = pick(&waits, applied, n);
        w.apply_entry(&entry(pick))?;
        applied |= 1 << pick;
    }
    Ok(to)
}

/// Entry `i`'s decoded part, if any.
fn at(parts: &[Option<Part>; MAX], i: usize) -> Option<Part> {
    parts.get(i).copied().flatten()
}

/// The earliest unapplied entry that waits on none (CR 613.8a, 613.7); else
/// the earliest unapplied entry on a loop of waits (613.8b).
fn pick(waits: &[u32; MAX], applied: u32, n: usize) -> usize {
    let open = |i: usize| applied & (1 << i) == 0;
    let get = |v: &[u32; MAX], i: usize| v.get(i).copied().unwrap_or(0);
    if let Some(i) = (0..n).find(|&i| open(i) && get(waits, i) == 0) {
        return i;
    }
    // Close each entry's waits over the others' (n at most 32).
    let mut reach = *waits;
    for _ in 0..n {
        let mut grew = false;
        for i in 0..n {
            let mut r = get(&reach, i);
            let mut bits = r;
            while bits != 0 {
                let j = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                r |= reach.get(j).copied().unwrap_or(0);
            }
            grew |= r != get(&reach, i);
            if let Some(x) = reach.get_mut(i) {
                *x = r;
            }
        }
        if !grew {
            break;
        }
    }
    (0..n)
        .find(|&i| open(i) && get(&reach, i) & (1 << i) != 0)
        .or_else(|| (0..n).find(|&i| open(i)))
        .unwrap_or(0)
}

/// Whether control entry `y` is a provider of control entry `x` (CR
/// 613.8a): `x` is a static whose source `y` reaches, and applying `y`
/// would give that source another controller, so `x`'s "you" changes.
fn provides(
    w: &Walk<'_, '_>,
    y: &CeEntry,
    py: Option<Part>,
    x: &CeEntry,
    px: Option<Part>,
) -> bool {
    let (Some(py), Some(px)) = (py, px) else {
        return false;
    };
    if py.op != Op::Control || px.op != Op::Control || x.record != NO_RECORD || !w.live(y) {
        return false;
    }
    let src = x.src as u16 as usize;
    let Some(now) = w.walk.get(src).map(super::ChEntry::controller) else {
        return false;
    };
    let seat = match (py.arg, py.from_regs) {
        (_, true) => match w.f.ce.get(y.record as usize) {
            Some(r) if y.record != NO_RECORD => r.regs.first().map_or(0, |&v| v as u8),
            _ => return false,
        },
        (Part::EFFECT_CONTROLLER, _) => effect_controller(w.f, w.walk, y),
        (a, _) => a as u8,
    };
    // CR 800.4a: a control effect for a departed seat changes nothing.
    if seat == now || w.f.left & seat_bit(usize::from(seat)) != 0 {
        return false;
    }
    w.reaches(y, &py, src)
}

impl Walk<'_, '_> {
    /// Whether `e` would have slot `o` among its members if it applied now:
    /// its fixed set once started, else its scope as the walk stands (the
    /// one-slot form of `members`).
    fn reaches(&self, e: &CeEntry, p: &Part, o: usize) -> bool {
        let w = self.words;
        let fixed = derive::has(self.started, e.effect as usize)
            .then(|| self.fixed_set(e.effect))
            .flatten();
        if let Some(set) = fixed.and_then(|k| self.sets.get(k * w..(k + 1) * w)) {
            return derive::has(set, o);
        }
        let you = effect_controller(self.f, self.walk, e);
        let pf = (self.pfs && e.record == NO_RECORD)
            .then(|| self.prog.part_filter(e.routine, e.part))
            .flatten();
        self.scoped(e, p, pf, you, o)
    }
}
