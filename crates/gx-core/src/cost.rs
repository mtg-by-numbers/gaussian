//! `gx-core::cost`: cost totals and payment order (CR 601.2f to h, 118).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The total cost (CR 601.2f): the base (the mana cost, or the chosen
//! alternative cost, CR 118.9), plus additional costs (118.8), plus
//! increases, minus reductions (118.7). A coloured reduction beyond the
//! coloured pips of its type reduces generic (118.7c), as does a `{C}`
//! reduction beyond the `{C}` pips (118.7d) and a snow reduction (118.7g); a
//! generic reduction touches only generic and never `{S}` (118.7a, 107.4h). Computed once and
//! locked into the `Cast` frame's cost plan.

use gx_prog::spell::{GENERIC, Pips, SNOW};

/// The `{C}` lane of [`Pips`]: the five coloured lanes come before it.
const COLOURLESS: usize = 5;

/// A pip vector whose generic lane is `u16` (CR 107.3a, 601.2f).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct WidePips {
    /// Non-generic pip counts `W, U, B, R, G, C, S`.
    pub typed: [u8; 7],
    /// Generic pip count (`0..=u16::MAX`).
    pub generic: u16,
}

/// A cost's pip counts: byte-lane [`Pips`] or 16-bit-generic [`WidePips`].
pub trait PipCost {
    /// Narrows to [`Pips`] when `generic <= u8::MAX`.
    fn as_pips(&self) -> Option<Pips>;
    /// Widens `self` to [`WidePips`].
    fn wide(&self) -> WidePips;
}
impl PipCost for Pips {
    #[inline(always)]
    fn as_pips(&self) -> Option<Pips> {
        Some(*self)
    }
    #[inline(always)]
    fn wide(&self) -> WidePips {
        WidePips::with_generic(*self, u16::from(self[GENERIC]))
    }
}
impl PipCost for WidePips {
    #[inline(always)]
    fn as_pips(&self) -> Option<Pips> {
        (self.generic <= 255).then(|| self.saturating_pips())
    }
    #[inline(always)]
    fn wide(&self) -> WidePips {
        *self
    }
}

impl WidePips {
    /// `p`'s typed lanes paired with a 16-bit generic count.
    #[inline]
    pub const fn with_generic(p: Pips, generic: u16) -> Self {
        let [w, u, b, r, g, c, s, _] = p;
        Self {
            typed: [w, u, b, r, g, c, s],
            generic,
        }
    }
    /// Decodes a 9-byte `PLAN..PLAN + 9` slice.
    #[inline]
    pub fn from_slice(s: Option<&[u8]>) -> Option<Self> {
        let &[w, u, b, r, g, c, s, lo, hi] = s? else {
            return None;
        };
        Some(Self::with_generic(
            [w, u, b, r, g, c, s, 0],
            u16::from_le_bytes([lo, hi]),
        ))
    }
    /// Encodes into `PLAN..PLAN + 8` (`u64`) and `PLAN + 8` (`u8`).
    #[inline]
    pub const fn to_frame_bytes(self) -> (u64, u8) {
        let [w, u, b, r, g, c, s] = self.typed;
        let lo = [w, u, b, r, g, c, s, self.generic as u8];
        (u64::from_le_bytes(lo), (self.generic >> 8) as u8)
    }
    /// Count of pip index `pip` (`0..7` typed/snow, `7` generic).
    #[inline]
    pub fn count(&self, pip: usize) -> u16 {
        let fb = if pip == GENERIC { self.generic } else { 0 };
        self.typed.get(pip).map_or(fb, |&n| u16::from(n))
    }
    /// Narrows to [`Pips`], saturating `generic` at `u8::MAX`.
    #[inline]
    pub fn saturating_pips(&self) -> Pips {
        let [w, u, b, r, g, c, s] = self.typed;
        [w, u, b, r, g, c, s, self.generic.min(255) as u8]
    }
}

/// [`total`] over a 16-bit generic lane (CR 107.3a, 601.2f, 118.7); `None` if
/// the net generic total after reductions exceeds `u16::MAX`.
pub fn total_wide(
    base: &WidePips,
    addl: &[Pips],
    inc: &Pips,
    (only, red): (&Pips, &Pips),
) -> Option<WidePips> {
    let (addl, inc, (only, red)) = read(addl, inc, (only, red));
    if increase_last(inc) {
        let late = total_wide(base, addl, &[0; 8], (only, red))?;
        let [w, u, b, r, g, c, s] = late.typed;
        let mut t = [w, u, b, r, g, c, s, 0];
        add(&mut t, inc);
        let generic = u16::try_from(u32::from(late.generic) + u32::from(inc[GENERIC])).ok()?;
        return Some(WidePips::with_generic(t, generic));
    }
    let [w, u, b, r, g, c, s] = base.typed;
    let mut t = [w, u, b, r, g, c, s, 0];
    let mut generic = u32::from(base.generic);
    for a in addl {
        add(&mut t, a);
        generic += u32::from(a[GENERIC]);
    }
    add(&mut t, inc);
    generic += u32::from(inc[GENERIC]);
    if *only != [0; 8] {
        return only_first_wide(t, generic, only, red);
    }
    if *red != [0; 8] {
        let mut extra = u32::from(snow(red[SNOW]));
        for (ty, (p, &r)) in t.iter_mut().take(SNOW).zip(red).enumerate() {
            let n = (*p).min(r);
            *p -= n;
            extra += u32::from(surplus(ty, n, r - n));
        }
        let g = generic_left(&mut t, red[GENERIC]);
        generic = generic.saturating_sub(u32::from(g) + extra);
    }
    u16::try_from(generic)
        .ok()
        .map(|g| WidePips::with_generic(t, g))
}

/// Engine point `increase-after-reduction` (CR 601.2f, 118.7a): wrong, a total
/// with an increase takes its reductions first and adds the increase after,
/// so a reduction that ran out of generic mana no longer reaches it.
#[inline(always)]
fn increase_last(inc: &Pips) -> bool {
    gx_state::mutant::on("increase-after-reduction") && *inc != [0; 8]
}

/// The additional costs, increases and reductions of a total as the engine
/// reads them: unchanged. The wrong engines drop the additional costs (point
/// `additional-dropped`, CR 118.8, 118.9d) or every increase and reduction
/// (point `mods-dropped`, CR 118.7, 118.9d).
#[inline(always)]
#[allow(clippy::type_complexity)]
fn read<'a>(
    addl: &'a [Pips],
    inc: &'a Pips,
    rs: (&'a Pips, &'a Pips),
) -> (&'a [Pips], &'a Pips, (&'a Pips, &'a Pips)) {
    const NONE: &Pips = &[0; 8];
    let addl = if gx_state::mutant::on("additional-dropped") {
        &[]
    } else {
        addl
    };
    if gx_state::mutant::on("mods-dropped") {
        (addl, NONE, (NONE, NONE))
    } else {
        (addl, inc, rs)
    }
}

/// The surplus `s` of a lane-`ty` reduction that took `n` pips, which lowers
/// generic (CR 118.7b to 118.7d). The wrong engines lose it: a coloured one
/// the cost has no pip of (point `coloured-reduction-lost`, 118.7b), a
/// coloured one past the pips of its colour (`coloured-surplus-lost`,
/// 118.7c), a `{C}` one past the `{C}` pips (`colourless-surplus-lost`,
/// 118.7d).
#[inline(always)]
fn surplus(ty: usize, n: u8, s: u8) -> u8 {
    let lost = (gx_state::mutant::on("coloured-reduction-lost") && ty < COLOURLESS && n == 0)
        || (gx_state::mutant::on("coloured-surplus-lost") && ty < COLOURLESS && n != 0)
        || (gx_state::mutant::on("colourless-surplus-lost") && ty == COLOURLESS);
    if lost { 0 } else { s }
}

/// The snow reduction `r`, which lowers generic (CR 118.7g); none for the
/// wrong engine (point `snow-reduction-lost`).
#[inline(always)]
fn snow(r: u8) -> u8 {
    if gx_state::mutant::on("snow-reduction-lost") {
        0
    } else {
        r
    }
}

/// The generic reduction `g` left for the generic pips (CR 118.7a): all of
/// it. The wrong engine (point `generic-reduces-colour`) takes it from the
/// coloured pips of `t` first.
#[inline(always)]
fn generic_left(t: &mut Pips, g: u8) -> u8 {
    if gx_state::mutant::on("generic-reduces-colour") {
        colour_first(t, g)
    } else {
        g
    }
}

/// [`generic_left`]'s wrong engine: `g` taken from the coloured lanes of `t`
/// in order, and what is left.
#[cold]
#[inline(never)]
fn colour_first(t: &mut Pips, mut g: u8) -> u8 {
    for p in t.iter_mut().take(COLOURLESS) {
        let n = (*p).min(g);
        *p -= n;
        g -= n;
    }
    g
}

fn add(a: &mut Pips, b: &Pips) {
    for (x, y) in a.iter_mut().zip(b) {
        *x = x.saturating_add(*y);
    }
}

/// Takes the coloured-only reductions `only` from the five coloured lanes of
/// `t`: each at most the coloured mana that is there, and the rest is dropped
/// (CR 601.2f, 118.7). Taken before the ordinary reductions, which is never
/// worse for the caster than another order. Returns the surplus only for the
/// wrong engine that lowers generic by it (`colour-only-reduces-generic`).
fn only_coloured(t: &mut Pips, only: &Pips) -> u32 {
    let mut surplus = 0u32;
    for (p, &r) in t.iter_mut().zip(only).take(5) {
        let n = (*p).min(r);
        *p -= n;
        surplus += u32::from(r - n);
    }
    if gx_state::mutant::on("colour-only-reduces-generic") {
        surplus
    } else {
        0
    }
}

/// The wrong engine that takes the coloured-only reductions after the others.
fn taken_last() -> bool {
    gx_state::mutant::on("colour-only-taken-last")
}

/// [`total_wide`] when a coloured-only reduction applies: off the hot path.
#[cold]
#[inline(never)]
fn only_first_wide(mut t: Pips, mut generic: u32, only: &Pips, red: &Pips) -> Option<WidePips> {
    let late = taken_last();
    if !late {
        generic = generic.saturating_sub(only_coloured(&mut t, only));
    }
    let mut extra = u32::from(snow(red[SNOW]));
    for (ty, (p, &r)) in t.iter_mut().take(SNOW).zip(red).enumerate() {
        let n = (*p).min(r);
        *p -= n;
        extra += u32::from(surplus(ty, n, r - n));
    }
    let g = generic_left(&mut t, red[GENERIC]);
    generic = generic.saturating_sub(u32::from(g) + extra);
    if late {
        generic = generic.saturating_sub(only_coloured(&mut t, only));
    }
    u16::try_from(generic)
        .ok()
        .map(|g| WidePips::with_generic(t, g))
}

/// [`total`] when a coloured-only reduction applies: off the hot path.
#[cold]
#[inline(never)]
fn only_first(mut t: Pips, only: &Pips, reduce: &Pips) -> Pips {
    let late = taken_last();
    let mut surplus = 0u32;
    if !late {
        surplus = only_coloured(&mut t, only);
    }
    ordinary(&mut t, reduce);
    if late {
        surplus = only_coloured(&mut t, only);
    }
    t[GENERIC] = t[GENERIC].saturating_sub(u8::try_from(surplus).unwrap_or(u8::MAX));
    t
}

/// The locked total of `base` plus `additional` and `increase`, less
/// `reduce` (CR 601.2f, 118.7). `reduce[SNOW]` lowers generic only (118.7g):
/// no reduction lowers a snow pip (107.4h).
pub fn total(base: &Pips, additional: &[Pips], increase: &Pips, reduce: &Pips) -> Pips {
    let (additional, increase, (_, reduce)) = read(additional, increase, (&[0; 8], reduce));
    if increase_last(increase) {
        let mut t = total(base, additional, &[0; 8], reduce);
        add(&mut t, increase);
        return t;
    }
    let mut t = *base;
    for a in additional {
        add(&mut t, a);
    }
    add(&mut t, increase);
    // No reduction (every listing of a program with no cost modifier): the
    // lanes below would each subtract zero, so the sum is the total.
    if *reduce == [0; 8] {
        return t;
    }
    ordinary(&mut t, reduce);
    t
}

/// [`total`], or [`total_with_only`] when `only` has a reduction.
#[inline(always)]
pub fn total_any(base: &Pips, additional: &[Pips], increase: &Pips, rs: (&Pips, &Pips)) -> Pips {
    if *rs.0 == [0; 8] {
        total(base, additional, increase, rs.1)
    } else {
        total_with_only(base, additional, increase, rs)
    }
}

/// [`total`] with `only`, the reductions that lower coloured mana only
/// (coloured lanes; never generic): they are taken first, at most the coloured
/// mana of the total, and the rest is dropped (CR 601.2f, 118.7).
#[cold]
#[inline(never)]
pub fn total_with_only(
    base: &Pips,
    additional: &[Pips],
    increase: &Pips,
    (only, reduce): (&Pips, &Pips),
) -> Pips {
    let (additional, increase, (only, reduce)) = read(additional, increase, (only, reduce));
    if increase_last(increase) {
        let mut t = total_with_only(base, additional, &[0; 8], (only, reduce));
        add(&mut t, increase);
        return t;
    }
    let mut t = *base;
    for a in additional {
        add(&mut t, a);
    }
    add(&mut t, increase);
    only_first(t, only, reduce)
}

/// The ordinary reductions of `reduce` taken from `t` (CR 118.7a to 118.7g).
#[inline(always)]
fn ordinary(t: &mut Pips, reduce: &Pips) {
    let mut extra = 0u8;
    for (ty, r) in reduce.iter().enumerate().take(SNOW) {
        if let Some(p) = t.get_mut(ty) {
            let n = (*p).min(*r);
            *p -= n;
            // A coloured or {C} surplus reduces generic (118.7c, 118.7d).
            extra = extra.saturating_add(surplus(ty, n, r - n));
        }
    }
    // A snow reduction lowers generic by that much (118.7g).
    extra = extra.saturating_add(snow(reduce.get(SNOW).copied().unwrap_or(0)));
    let g = generic_left(t, reduce.get(GENERIC).copied().unwrap_or(0)).saturating_add(extra);
    if let Some(p) = t.get_mut(GENERIC) {
        *p = p.saturating_sub(g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `{C}` lane of [`Pips`]: the five coloured lanes come before it.
    const C: usize = 5;

    fn pips(set: &[(usize, u8)]) -> Pips {
        let mut p: Pips = [0; 8];
        for &(i, n) in set {
            p[i] = n;
        }
        p
    }

    #[test]
    fn colourless_reduction_past_the_colourless_pips_reduces_generic() {
        // 118.7d: {3}{C} less {C}{C}{C} leaves no {C} and {1}.
        let t = total(
            &pips(&[(GENERIC, 3), (C, 1)]),
            &[],
            &[0; 8],
            &pips(&[(C, 3)]),
        );
        assert_eq!((t[C], t[GENERIC]), (0, 1));
    }

    #[test]
    fn snow_reduction_reduces_generic_only() {
        // 118.7g: {3}{S} less {S}{S} is {1}{S}.
        let t = total(
            &pips(&[(GENERIC, 3), (SNOW, 1)]),
            &[],
            &[0; 8],
            &pips(&[(SNOW, 2)]),
        );
        assert_eq!((t[SNOW], t[GENERIC]), (1, 1));
    }

    #[test]
    fn wide_pips_round_trip_and_total_wide() {
        let w = WidePips::with_generic(pips(&[(1, 2)]), 1198);
        let (lo, hi) = w.to_frame_bytes();
        let lo = lo.to_le_bytes();
        assert_eq!(
            WidePips::with_generic(lo, u16::from_le_bytes([lo[7], hi])),
            w
        );
        let t = total_wide(
            &w,
            &[],
            &[0; 8],
            (&[0; 8], &pips(&[(1, 3), (SNOW, 1), (GENERIC, 4)])),
        )
        .unwrap();
        assert_eq!((t.typed[1], t.generic), (0, 1192));
        let max = WidePips::with_generic([0; 8], u16::MAX);
        assert!(total_wide(&max, &[], &pips(&[(GENERIC, 1)]), (&[0; 8], &[0; 8])).is_none());
    }

    #[test]
    fn coloured_only_never_lowers_generic_and_is_taken_first() {
        // {2}{W}: a white-only reduction of one takes the {W}, never {2}.
        let base = pips(&[(0, 1), (GENERIC, 2)]);
        let t = total_with_only(&base, &[], &[0; 8], (&pips(&[(0, 1)]), &[0; 8]));
        assert_eq!((t[0], t[GENERIC]), (0, 2));
        // More than the white there is: the rest is dropped.
        let t = total_with_only(&base, &[], &[0; 8], (&pips(&[(0, 3)]), &[0; 8]));
        assert_eq!((t[0], t[GENERIC]), (0, 2));
        // With an ordinary white reduction too, first gives {1}, last would give {2}.
        let t = total_with_only(&base, &[], &[0; 8], (&pips(&[(0, 1)]), &pips(&[(0, 1)])));
        assert_eq!((t[0], t[GENERIC]), (0, 1));
    }

    #[test]
    fn coloured_only_ignores_other_colours_colourless_and_snow() {
        // {3}{U} less {W}{U}{B}{R}{G}: {3}.
        let base = pips(&[(1, 1), (GENERIC, 3)]);
        let all = pips(&[(0, 1), (1, 1), (2, 1), (3, 1), (4, 1)]);
        let t = total_with_only(&base, &[], &[0; 8], (&all, &[0; 8]));
        assert_eq!((t[1], t[GENERIC]), (0, 3));
        // {C} and {S} are no colour.
        let base = pips(&[(C, 1), (SNOW, 1), (GENERIC, 1)]);
        let t = total_with_only(&base, &[], &[0; 8], (&pips(&[(C, 2), (SNOW, 2)]), &[0; 8]));
        assert_eq!(t, base);
    }

    #[test]
    fn coloured_only_lowers_coloured_additional_and_not_increase_generic() {
        // A kicker's {W} is lowered; an increase of {1} is not.
        let t = total_with_only(
            &pips(&[(0, 1), (GENERIC, 1)]),
            &[pips(&[(0, 1)])],
            &pips(&[(GENERIC, 1)]),
            (&pips(&[(0, 2)]), &[0; 8]),
        );
        assert_eq!((t[0], t[GENERIC]), (0, 2));
    }
}
