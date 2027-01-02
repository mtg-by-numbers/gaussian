//! Scratch trial application for CR 613.8a dependency checks.
//!
//! Applies one candidate provider part to stack copies of its members in R
//! (at most [`super::MAX`] copies: more is a counted capacity stall) and
//! tests whether another entry's scope accepts a copied entry. Nothing
//! allocates.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

use super::{Entry, MAX};
use crate::ce::part::{Op, Part};
use crate::ce::{self, NO_RECORD};
use crate::chars::{ID, MAX_WORDS, Walk, apply, copy, effect_controller, subtype, types};
use crate::derive::{self, DeriveError};
use gx_state::store::d06_layers::{CeEntry, ChEntry};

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
/// During speculative dependency probing, a subtype-cell capacity overflow
/// leaves `x` untouched rather than aborting the probe: the real apply path
/// (`Walk::apply_entry`) still reports `DeriveError::Capacity` if a >8-subtype
/// permanent genuinely arises once dependencies are ordered.
fn apply_one(
    w: &Walk<'_, '_>,
    p: &Part,
    x: &mut ChEntry,
    (ctl, src): (u8, u32),
    regs: Option<[i16; 3]>,
) -> Result<(), DeriveError> {
    match (p.op, regs) {
        (Op::Copy, Some(r)) => copy::apply(w.prog, w.f, (None, x), r),
        (Op::Copy, None) => {}
        (Op::SetTypes | Op::RemoveTypes, _) => {
            apply(p, x, (ctl, w.f.left), regs);
            subtype::retain_fitting(w.prog, x, types(x));
        }
        (op, _) if subtype::is_op(op) => {
            let mut tmp = *x;
            match subtype::apply(w.prog, &mut tmp, &subtype::with_regs(p, regs)) {
                Ok(()) => *x = tmp,
                Err(DeriveError::Capacity(_)) => {}
                Err(e) => return Err(e),
            }
        }
        (Op::GrantKeywordsOf, _) => {
            for arg in w.keywords_of(p, ctl, src)?.args() {
                let one = Part {
                    op: Op::AddKeywords,
                    arg,
                    ..*p
                };
                apply(&one, x, (ctl, w.f.left), None);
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
    by: (u8, u32),
    regs: Option<[i16; 3]>,
    pt_delta: Option<(i16, i16)>,
) -> Result<(), DeriveError> {
    if let Some((dp, dt)) = pt_delta {
        if py.op == Op::SetPtCount {
            let (sp, st) = gx_prog::count::unpack_scale(
                gx_prog::count::scale_word(py.arg, py.ext),
                py.p,
                py.t,
            );
            if sp != 0 {
                after.power = dp;
            }
            if st != 0 {
                after.toughness = dt;
            }
        } else {
            after.power = after.power.saturating_add(dp);
            after.toughness = after.toughness.saturating_add(dt);
        }
        Ok(())
    } else {
        apply_one(w, py, after, by, regs)
    }
}

/// Applies `y`'s part to stack copies of `y`'s members in R, writing each
/// `(slot, after)` into `out` and returning the count. More than [`MAX`]
/// members is [`DeriveError::Capacity`], never a silent fallback: the
/// caller then runs the trial window by window ([`windowed`]).
pub(super) fn applies(
    w: &Walk<'_, '_>,
    y: &Entry,
    out: &mut [Copy; MAX],
) -> Result<usize, DeriveError> {
    applies_in(w, y, ALL, out)
}

/// Every slot: the one window of a trial whose members fit in [`MAX`] copies.
pub(in crate::chars) const ALL: (usize, usize) = (0, usize::MAX);

/// [`applies`] over the members in slot window `win` only.
pub(super) fn applies_in(
    w: &Walk<'_, '_>,
    y: &Entry,
    win: (usize, usize),
    out: &mut [Copy; MAX],
) -> Result<usize, DeriveError> {
    #[cfg(debug_assertions)]
    counter::bump();
    let Some(py) = y.part else {
        return Ok(0);
    };
    let fixed = w.fixed(&y.ce);
    let mut buf = [0u32; MAX_WORDS];
    let mem = buf.get_mut(..w.words).ok_or(DeriveError::Mismatch)?;
    if win == ALL {
        w.members(&y.ce, &py, fixed, mem);
    } else {
        w.members_in(&y.ce, &py, fixed, win, mem);
    }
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
        let own = w.pt_count_delta_of(&py, (ctl, si), pt_delta);
        apply_part(w, &py, &mut after, (ctl, y.ce.src), regs, own)?;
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
            let own = w.pt_count_delta_of(py, (ctl, si), pt_delta);
            apply_part(w, py, &mut existing.entry, (ctl, y.ce.src), regs, own)?;
            continue;
        }
        let Some(&base) = w.walk.get(si) else {
            continue;
        };
        let Some(dst) = out.get_mut(*n) else {
            return Err(DeriveError::Capacity(ID));
        };
        let mut after = base;
        let own = w.pt_count_delta_of(py, (ctl, si), pt_delta);
        apply_part(w, py, &mut after, (ctl, y.ce.src), regs, own)?;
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
/// delegates directly to [`applies`]. More than [`MAX`] members is
/// [`DeriveError::Capacity`]: the caller runs [`windowed`].
pub(super) fn applies_group(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    out: &mut [Copy; MAX],
) -> Result<usize, DeriveError> {
    applies_group_in(w, buf, y_mask, ALL, out)
}

/// [`applies_group`] over the members in slot window `win` only: each part
/// applies to the window's members in part order, as over the whole set.
pub(super) fn applies_group_in(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    win: (usize, usize),
    out: &mut [Copy; MAX],
) -> Result<usize, DeriveError> {
    if y_mask == 0 {
        return Ok(0);
    }
    if y_mask.count_ones() == 1 {
        let Some(y) = buf.get(y_mask.trailing_zeros() as usize) else {
            return Ok(0);
        };
        return applies_in(w, y, win, out);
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
            let fixed = w.fixed(&y.ce);
            let mem = part_buf.get_mut(..w.words).ok_or(DeriveError::Mismatch)?;
            mem.fill(0);
            if win == ALL {
                w.members(&y.ce, &py, fixed, mem);
            } else {
                w.members_in(&y.ce, &py, fixed, win, mem);
            }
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

/// A trial whose members do not fit in [`MAX`] copies (#1994: an effect over
/// more objects than that), run window by window: `fill` writes the copies of
/// one span of [`MAX`] slots of the walk (at most [`MAX`] members, so it
/// never overflows) and `visit` reads them with the window; the first window
/// `visit` answers true for ends it. The windows partition every slot, so
/// each member is tried once, as in one pass. Cold: a trial that fits never
/// comes here.
#[cold]
#[inline(never)]
pub(super) fn windowed(
    w: &Walk<'_, '_>,
    mut fill: impl FnMut((usize, usize), &mut [Copy; MAX]) -> Result<usize, DeriveError>,
    mut visit: impl FnMut(&[Copy], (usize, usize)) -> bool,
) -> Result<bool, DeriveError> {
    let mut out = [Copy::ZERO; MAX];
    for lo in (0..w.walk.len()).step_by(MAX) {
        let win = (lo, lo + MAX);
        let n = fill(win, &mut out)?;
        if visit(out.get(..n).unwrap_or(&[]), win) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Streaming single-part [`any_copy`]: computes `y`'s members once and tests
/// `hit` on one stack [`Copy`] per member, stopping at the first match without
/// buffering up to [`MAX`] copies or retrying through [`windowed`].
fn any_copy_single(
    w: &Walk<'_, '_>,
    y: &Entry,
    hit: &mut impl FnMut(&Copy) -> bool,
) -> Result<bool, DeriveError> {
    #[cfg(debug_assertions)]
    counter::bump();
    let Some(py) = y.part else {
        return Ok(false);
    };
    let fixed = w.fixed(&y.ce);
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
    for si in derive::members(mem) {
        let Some(&base) = w.walk.get(si) else {
            continue;
        };
        let mut after = base;
        let own = w.pt_count_delta_of(&py, (ctl, si), pt_delta);
        apply_part(w, &py, &mut after, (ctl, y.ce.src), regs, own)?;
        let copy = Copy {
            slot: si as u16,
            entry: after,
        };
        if hit(&copy) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `hit` holds for any trial copy of effect group `y_mask` (CR
/// 613.8a): single-part groups stream one copy at a time on the stack;
/// multi-part groups run one pass when their members fit in [`MAX`] copies,
/// else [`windowed`].
pub(super) fn any_copy(
    w: &Walk<'_, '_>,
    buf: &[Entry],
    y_mask: u32,
    mut hit: impl FnMut(&Copy) -> bool,
) -> Result<bool, DeriveError> {
    if y_mask == 0 {
        return Ok(false);
    }
    if y_mask.count_ones() == 1 {
        let Some(y) = buf.get(y_mask.trailing_zeros() as usize) else {
            return Ok(false);
        };
        return any_copy_single(w, y, &mut hit);
    }
    let mut copies = [Copy::ZERO; MAX];
    match applies_group(w, buf, y_mask, &mut copies) {
        Ok(n) => Ok(copies.iter().take(n).any(&mut hit)),
        Err(DeriveError::Capacity(_)) => windowed(
            w,
            |win, out| applies_group_in(w, buf, y_mask, win, out),
            |cs, _| cs.iter().any(&mut hit),
        ),
        Err(e) => Err(e),
    }
}

/// [`Walk::cond_holds_over`] for entry `e` over a trial too large for one
/// pass ([`windowed`]): a `CONTROLS_AT_LEAST` count is summed window by
/// window and compared once; any other condition reads no trial copy.
#[cold]
#[inline(never)]
pub(super) fn holds_over_windowed(
    w: &Walk<'_, '_>,
    fill: impl FnMut((usize, usize), &mut [Copy; MAX]) -> Result<usize, DeriveError>,
    e: &CeEntry,
) -> Result<bool, DeriveError> {
    if w.controls_over(e, &[], (0, 0)).is_none() {
        return Ok(w.cond_holds_over(e, &[]));
    }
    let (mut total, mut need) = (0, 0);
    windowed(w, fill, |over, win| {
        if let Some((n, k)) = w.controls_over(e, over, win) {
            (total, need) = (total + n, k);
        }
        false
    })?;
    Ok(super::super::scope::negate::turned(
        w,
        e,
        need == 0 || total >= need,
    ))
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
    apply_one(w, &py, &mut after, (ctl, y.ce.src), regs)?;
    Ok(after)
}

/// Whether slot `si` with working characteristics `c` would be a member of `x`
/// in `w` (the single-slot form of `Walk::members`).
pub(super) fn member_in(w: &Walk<'_, '_>, x: &Entry, c: &ChEntry, si: usize) -> bool {
    let Some(px) = x.part else {
        return false;
    };
    if let Some(fixed) = w.fixed(&x.ce) {
        return w.fixed_has(fixed, si);
    }
    let you = effect_controller(w.f, w.walk, &x.ce);
    let pf = (w.pfs && x.ce.record == NO_RECORD)
        .then(|| w.prog.part_filter(x.ce.routine, x.ce.part))
        .flatten();
    w.scope_ok(&x.ce, &px, pf, you, c, si)
}
