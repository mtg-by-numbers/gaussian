//! `gx-core::control::activate::afford::kept`: the permanents an activation's
//! cost leg takes, kept out of the mana that would take them first (CR 602.2b,
//! 601.2g, 601.2h, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Mana abilities are activated before the costs are paid, so a permanent a
//! sacrifice, return, exile or counters leg takes must still be on the
//! battlefield once the mana is made. `costs::lost` keeps a mana source the leg
//! cannot spare by itself. It does not see two candidates that each cover for
//! the other, or a permanent that is no mana source but that another source's
//! sacrifice leg takes. Here the listing keeps a set of the leg's candidates in
//! the first half of a [`Lost`] set before the potential walk. Their mana
//! abilities that take them away, and other sources' sacrifice legs, cannot have
//! them. Their `{T}` mana abilities still count, because the leg is paid after
//! the mana. This is the activation twin of the cast listing's check for a
//! required sacrifice (`cast::required_cost`, #6241).

use gx_prog::spell::{Ability, Leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::limit::{self, Limit};
use gx_state::rng::ChanceSource;
use gx_view::derive::ViewId;

use super::super::bar::{self, Lost};
use super::super::try_potential_into_without_life;
use super::super::{
    Ctx, GameStore, Met, SLOT_WORDS, StepError, ability_of, bits, costs, mana_mask, try_controlled,
};
use crate::control::cast::costs::{GUARD_MAX, TAP_SET_MAX, some_set};
use crate::mana::Supply;

/// What the payment test barred before this one: the reserved `{T}` source, the
/// [`Lost`] set, the slot inner mana abilities may not take, and the energy the
/// ability's own cost spends.
pub(super) type Barred<'a> = (Option<u16>, Option<&'a Lost>, Option<costs::Outer>, u32);

/// Whether [`pays`] would keep every candidate of `l` for free, so its answer is
/// the one given before, asked with no pull and no candidate walk (the common
/// case: most boards have no mana source that takes a permanent away).
///
/// # Why it is exact
///
/// With nothing barred, no source of the seat in `among`'s first half, and no
/// leg of the full walk that looked at a permanent ([`Met::took_any`]), every
/// candidate [`pays`] meets is free, so it answers yes once the leg has its
/// picks. Every caller of the mana test has found those picks first: the
/// listing (`try_ready_in`, `cost_only`, `flex`) asks `costs::payable` before
/// the mana, with the same candidate context (`removes_self` holds only beside
/// another leg), and an X total (`xcost::pays_at`) asks it of the leg resolved
/// for that X. A leg whose filter reads X (`xcost::pays_at` bounding X) is not
/// asked first, so it is left to [`pays`].
#[inline]
pub(super) fn uncontested(
    l: &Leg,
    barred: Barred<'_>,
    (met, among): (&Met, Option<&Lost>),
) -> bool {
    let (reserved, lost, _, energy) = barred;
    reserved.is_none()
        && lost.is_none()
        && energy == 0
        && !l.filter.reads_x()
        && among.is_some_and(|a| a.iter().take(SLOT_WORDS).all(|&w| w == 0))
        && !met.took_any()
}

/// Most potential walks one set search may take; a search that would take more
/// leaves the answer given before.
pub(in super::super) const SETS_MAX: usize = 64;

/// Whether `pays` still holds once `l`'s picks are kept for it, for an ability
/// the potential less `barred` pays (CR 601.2h, 118.3); `units` is the number of
/// mana units its total takes. `met` is what the full walk met, and `among`
/// holds the seat's sources that have a mana ability that takes them away
/// ([`Lost`]'s first half, from `costs::lost_with`).
///
/// # Why it is exact
///
/// A payment of `units` units activates at most `units` mana abilities that
/// each add a unit it spends, and such an ability takes away at most one
/// permanent (itself, or the one its leg sacrifices), as `costs::lost`'s tap
/// reserve also counts. So a leg with `units` candidates past its picks keeps
/// enough whatever the mana takes: the answer is the one given before, and the
/// candidates past that count are never looked at. A mana ability that costs mana
/// is fed by others that add no unit of the payment (CR 602.2b), so where the seat
/// has one that count says nothing ([`fed`]), and every candidate is looked at. With nothing barred, a
/// candidate that has no such mana ability and that no leg of the full walk
/// looked at ([`Met::took_slot`]) changes no step of the walk when it is kept,
/// so it is kept for free. When enough are free, the answer is again the one
/// given before, with no walk. Otherwise the other candidates are contested.
/// Keeping all of them takes the most from the potential, so when that walk
/// pays, any set of them does. When there are no more of them than the leg
/// needs, that one walk is the answer. Otherwise each set of the size it needs
/// is walked. A walk that built its supply short (`env.mana_approx`), a set over
/// [`TAP_SET_MAX`], or a search over [`SETS_MAX`] walks leaves the answer given
/// before.
#[cold]
#[inline(never)]
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, ab): (u8, u16, &Ability<'_>),
    (l, units): (&Leg, usize),
    barred: Barred<'_>,
    (met, among): (&Met, Option<&Lost>),
    pays: &impl Fn(&Supply) -> bool,
) -> Result<bool, StepError> {
    // Engine point (CR 601.2h, 118.3): wrong, the leg's candidates are counted
    // as mana too.
    if gx_state::mutant::on("act-cost-leg-unreserved") {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let n = usize::from(costs::takes(l));
    let (reserved, lost, _, energy) = barred;
    let plain = reserved.is_none() && lost.is_none() && energy == 0;
    let who: costs::Who = (seat, slot, costs::removes_self(ab), None, None);
    let (mut cands, mut k, mut free, mut over) = ([0u16; GUARD_MAX], 0usize, 0usize, false);
    let mut enough = n + units;
    loop {
        (k, free) = (0, 0);
        costs::each_unordered(cx, l, who, |c| {
            let kept_free =
                plain && !met.took_slot(c) && among.is_some_and(|a| !bar::lost_bit(a, 0, c));
            if kept_free {
                free += 1;
            } else if let Some(x) = cands.get_mut(k) {
                *x = c;
                k += 1;
            } else {
                over = true;
            }
            free < n && free + k < enough && !over
        });
        if free >= n || over {
            return Ok(true);
        }
        if free + k < enough {
            break;
        }
        // Engine point (CR 602.2b): wrong, the count holds beside a mana ability that costs mana.
        if gx_state::mutant::on("act-kept-count-past-fed-mana") || !fed(cx, seat)? {
            return Ok(true);
        }
        enough = usize::MAX;
    }
    let need = n - free;
    let contested = cands.get(..k).unwrap_or(&[]);
    if walk_pays(cx, seat, (barred, met), contested.iter().copied(), pays)? {
        return Ok(true);
    }
    if k <= need {
        return Ok(false);
    }
    if limit::over(Limit::Sets, need > TAP_SET_MAX || sets(k, need) > SETS_MAX) {
        return Ok(true);
    }
    some_set(contested, None, need, &mut |set| {
        walk_pays(cx, seat, (barred, met), set.into_iter().flatten(), pays)
    })
}

/// Whether some mana ability of `seat` costs mana, which other mana abilities make first.
fn fed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    for slot in bits(&try_controlled(cx, seat, true)?) {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let prog = cx.env.derive.prog;
            if ability_of(cx.g, &*cx.d, prog, slot, i).is_some_and(|ab| ab.cost != [0; 8]) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// How many sets of `need` there are among `k` candidates, counted up to past
/// [`SETS_MAX`].
pub(in super::super) fn sets(k: usize, need: usize) -> usize {
    let mut c = 1usize;
    for i in 0..need {
        c = c.saturating_mul(k - i) / (i + 1);
        if c > SETS_MAX {
            return c;
        }
    }
    c
}

/// Whether the potential less `barred`, with the `kept` slots in the first half
/// of its [`Lost`] set, pays: or the walk built it short, which leaves the
/// answer given before. A source the tap legs may take is also kept from them all, by
/// a second walk (`costs::Outer::untouched`).
fn walk_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ((reserved, lost, outer, energy), met): (Barred<'_>, &Met),
    kept: impl Iterator<Item = u16>,
    pays: &impl Fn(&Supply) -> bool,
) -> Result<bool, StepError> {
    let mut set = lost.copied().unwrap_or([0; 2 * SLOT_WORDS]);
    for c in kept {
        if let Some(w) = set.get_mut(usize::from(c) / 32) {
            *w |= 1 << (c % 32);
        }
    }
    let approx = cx.env.mana_approx;
    let untouched = outer.and_then(|o| o.untouched(met)).map(Some);
    for outer in core::iter::once(outer).chain(untouched) {
        let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
        try_potential_into_without_life(
            cx,
            seat,
            ([reserved, None], Some(&set), outer),
            (0, energy),
            (&mut s, None, None),
        )?;
        if !super::is_exact(&s, approx, cx.env.mana_approx) || pays(&s) {
            return Ok(true);
        }
    }
    Ok(false)
}
