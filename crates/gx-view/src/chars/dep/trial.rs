//! Scratch trial application for CR 613.8a dependency checks.
//!
//! Applies one candidate provider part to stack copies of its members in R
//! (at most [`super::MAX`] copies: more is a counted capacity stall) and
//! tests whether another entry's scope accepts a copied entry. Nothing
//! allocates.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX};
use crate::ce::part::{Op, Part, copy_val};
use crate::ce::{self, NO_RECORD};
use crate::chars::{ID, MAX_WORDS, Walk, apply, copy, effect_controller, subtype, types};
use crate::derive::{self, DeriveError};
use gx_state::store::d06_layers::ChEntry;

#[cfg(debug_assertions)]
mod counter {
    use core::sync::atomic::{AtomicU32, Ordering};

    static TRIALS: AtomicU32 = AtomicU32::new(0);

    pub(super) fn bump() {
        TRIALS.fetch_add(1, Ordering::Relaxed);
    }

    pub(in crate::chars) fn get() -> u32 {
        TRIALS.load(Ordering::Relaxed)
    }
}

/// Number of scratch trial applications run since process start; compiled only
/// under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn count() -> u32 {
    counter::get()
}

/// One slot copied and mutated by [`applies`].
#[derive(Clone, Copy)]
pub(in crate::chars) struct Copy {
    /// Slot index in `walk`.
    pub(in crate::chars) slot: u16,
    /// Working characteristics after the trial part applied.
    pub(in crate::chars) entry: ChEntry,
}

impl Copy {
    pub(super) const ZERO: Self = Self {
        slot: 0,
        entry: ChEntry::ZERO,
    };
}

/// Applies part `p` to one working entry `x`, matching `Walk::apply_entry`.
/// During speculative dependency probing, a 4-cell subtype capacity overflow
/// leaves `x` untouched rather than aborting the probe: the real apply path
/// (`Walk::apply_entry`) still reports `DeriveError::Capacity` if a >4-subtype
/// permanent genuinely arises once dependencies are ordered.
fn apply_one(
    w: &Walk<'_, '_>,
    p: &Part,
    x: &mut ChEntry,
    ctl: u8,
    regs: Option<[i16; 3]>,
) -> Result<(), DeriveError> {
    match (p.op, regs) {
        (Op::Copy, Some(r)) => copy::apply(w.prog, x, copy_val::from_regs(r)),
        (Op::Copy, None) => {}
        (Op::SetTypes | Op::RemoveTypes, _) => {
            apply(p, x, (ctl, w.f.left), regs);
            subtype::retain_fitting(w.prog, x, types(x));
        }
        (op, _) if subtype::is_op(op) => {
            let mut tmp = *x;
            match subtype::apply(w.prog, &mut tmp, p) {
                Ok(()) => *x = tmp,
                Err(DeriveError::Capacity(_)) => {}
                Err(e) => return Err(e),
            }
        }
        _ => apply(p, x, (ctl, w.f.left), regs),
    }
    Ok(())
}

/// Applies `py` (either counted P/T delta or `apply_one`) to `after`.
fn apply_part(
    w: &Walk<'_, '_>,
    py: &Part,
    after: &mut ChEntry,
    ctl: u8,
    regs: Option<[i16; 3]>,
    pt_delta: Option<(i16, i16)>,
) -> Result<(), DeriveError> {
    if let Some((dp, dt)) = pt_delta {
        if py.op == Op::SetPtCount {
            (after.power, after.toughness) = (dp, dt);
        } else {
            after.power = after.power.saturating_add(dp);
            after.toughness = after.toughness.saturating_add(dt);
        }
        Ok(())
    } else {
        apply_one(w, py, after, ctl, regs)
    }
}

/// Applies `y`'s part to stack copies of `y`'s members in R, writing each
/// `(slot, after)` into `out` and returning the count. More than [`MAX`]
/// members is [`DeriveError::Capacity`], never a silent fallback.
pub(super) fn applies(
    w: &Walk<'_, '_>,
    y: &Entry,
    out: &mut [Copy; MAX],
) -> Result<usize, DeriveError> {
    #[cfg(debug_assertions)]
    counter::bump();
    let Some(py) = y.part else {
        return Ok(0);
    };
    let started = derive::has(w.started, y.ce.effect as usize);
    let fixed = started.then(|| w.fixed_set(y.ce.effect)).flatten();
    let mut buf = [0u32; MAX_WORDS];
    let mem = buf.get_mut(..w.words).ok_or(DeriveError::Mismatch)?;
    w.members(&y.ce, &py, fixed, mem);
    let ctl = effect_controller(w.f, w.walk, &y.ce);
    let pt_delta = py
        .op
        .is_pt_count()
        .then(|| w.pt_count_delta(&py, ctl, &y.ce));
    let regs = (y.ce.record != NO_RECORD)
        .then(|| w.f.ce.get(y.ce.record as usize).map(|r| r.regs))
        .flatten();
    let mut n = 0;
    for si in derive::members(mem) {
        let Some(&base) = w.walk.get(si) else {
            continue;
        };
        let Some(dst) = out.get_mut(n) else {
            return Err(DeriveError::Capacity(ID));
        };
        let mut after = base;
        apply_part(w, &py, &mut after, ctl, regs, pt_delta)?;
        *dst = Copy {
            slot: si as u16,
            entry: after,
        };
        n += 1;
    }
    Ok(n)
}

/// Applies one part `y` of a multi-part effect group onto the accumulated trial
/// copies in `out[..*n]`, reusing `fixed_mem` once the first live `MULTI` part
/// fixes the effect's member set (CR 613.6).
fn apply_group_part(
    w: &Walk<'_, '_>,
    y: &Entry,
    py: &Part,
    mem: &[u32],
    out: &mut [Copy; MAX],
    n: &mut usize,
) -> Result<(), DeriveError> {
    let ctl = effect_controller(w.f, w.walk, &y.ce);
    let pt_delta = py
        .op
        .is_pt_count()
        .then(|| w.pt_count_delta(py, ctl, &y.ce));
    let regs = (y.ce.record != NO_RECORD)
        .then(|| w.f.ce.get(y.ce.record as usize).map(|r| r.regs))
        .flatten();
    for si in derive::members(mem) {
        if let Some(existing) = out.iter_mut().take(*n).find(|c| usize::from(c.slot) == si) {
            apply_part(w, py, &mut existing.entry, ctl, regs, pt_delta)?;
            continue;
        }
        let Some(&base) = w.walk.get(si) else {
            continue;
        };
        let Some(dst) = out.get_mut(*n) else {
            return Err(DeriveError::Capacity(ID));
        };
        let mut after = base;
        apply_part(w, py, &mut after, ctl, regs, pt_delta)?;
        *dst = Copy {
            slot: si as u16,
            entry: after,
        };
        *n += 1;
    }
    Ok(())
}

/// Applies every part of effect group `y_mask` in ascending part order onto
/// stack copies in `out`, returning the slot count. A single-part group
/// delegates directly to [`applies`].
pub(super) fn applies_group(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    out: &mut [Copy; MAX],
) -> Result<usize, DeriveError> {
    if y_mask == 0 {
        return Ok(0);
    }
    if y_mask.count_ones() == 1 {
        let Some(y) = buf.get(y_mask.trailing_zeros() as usize) else {
            return Ok(0);
        };
        return applies(w, y, out);
    }
    #[cfg(debug_assertions)]
    counter::bump();
    let mut n = 0;
    let mut fixed_buf = [0u32; MAX_WORDS];
    let mut part_buf = [0u32; MAX_WORDS];
    let mut has_local_fixed = false;
    let mut local_started = false;
    let mut ym = y_mask;
    while ym != 0 {
        let yi = ym.trailing_zeros() as usize;
        ym &= ym - 1;
        let Some(y) = buf.get(yi) else {
            continue;
        };
        let Some(py) = y.part else {
            continue;
        };
        if !local_started && !w.live(&y.ce) {
            continue;
        }
        if has_local_fixed {
            let mem = fixed_buf.get(..w.words).ok_or(DeriveError::Mismatch)?;
            apply_group_part(w, y, &py, mem, out, &mut n)?;
        } else {
            let started = local_started || derive::has(w.started, y.ce.effect as usize);
            let fixed = started.then(|| w.fixed_set(y.ce.effect)).flatten();
            let mem = part_buf.get_mut(..w.words).ok_or(DeriveError::Mismatch)?;
            mem.fill(0);
            w.members(&y.ce, &py, fixed, mem);
            if !started && y.ce.flags & ce::flag::MULTI != 0 {
                if let Some(dst) = fixed_buf.get_mut(..w.words) {
                    dst.copy_from_slice(mem);
                }
                has_local_fixed = true;
            }
            apply_group_part(w, y, &py, mem, out, &mut n)?;
        }
        local_started = true;
    }
    Ok(n)
}

/// Applies `y`'s part to a stack copy of one working entry `base`, returning
/// the trial result (CR 613.8a single-slot trial, e.g. layer-6 existence).
pub(super) fn apply_slot(
    w: &Walk<'_, '_>,
    y: &Entry,
    base: &ChEntry,
) -> Result<ChEntry, DeriveError> {
    #[cfg(debug_assertions)]
    counter::bump();
    let Some(py) = y.part else {
        return Ok(*base);
    };
    let ctl = effect_controller(w.f, w.walk, &y.ce);
    let regs = (y.ce.record != NO_RECORD)
        .then(|| w.f.ce.get(y.ce.record as usize).map(|r| r.regs))
        .flatten();
    let mut after = *base;
    apply_one(w, &py, &mut after, ctl, regs)?;
    Ok(after)
}

/// Whether slot `si` with working characteristics `c` would be a member of `x`
/// in `w` (the single-slot form of `Walk::members`).
pub(super) fn member_in(w: &Walk<'_, '_>, x: &Entry, c: &ChEntry, si: usize) -> bool {
    let Some(px) = x.part else {
        return false;
    };
    let fixed = derive::has(w.started, x.ce.effect as usize)
        .then(|| w.fixed_set(x.ce.effect))
        .flatten();
    if let Some(set) = fixed.and_then(|k| w.sets.get(k * w.stride..k * w.stride + w.words)) {
        return derive::has(set, si);
    }
    let you = effect_controller(w.f, w.walk, &x.ce);
    let pf = (w.pfs && x.ce.record == NO_RECORD)
        .then(|| w.prog.part_filter(x.ce.routine, x.ce.part))
        .flatten();
    w.scope_ok(&x.ce, &px, pf, you, c, si)
}
