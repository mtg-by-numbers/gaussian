//! `gx-core::control::activate::tap_cost::pairing`: the payment window's second look at
//! the abilities of a source whose total the first supply does not pay, where another
//! source's cost taps a permanent (CR 601.2g, 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "A tap
//! gives up the source's other abilities".
//!
//! A supply walk pairs a tap cost with a permanent before it knows the total, maybe with
//! one that makes a colour the total needs while another would do, or count a tap cost short.
//! So "the supply does not pay" is no proof there. The bound of [`More`] decides, from above, so
//! in doubt the ability stays listed. What it refuses is still tried with each permanent choosing
//! the other way in turn ([`pays_for_taps`]): every supply that asks is one the rules allow.

use super::super::potential::{life_cost, pays_for_taps, takes_untapped};
use super::super::question::after as after_use;
use super::super::{Met, plain, try_potential_into_without_life, walk};
use super::another::{PEERS, Tapped, after, made_by, strike};
use super::more::More;
use super::*;
use crate::mana::Supply;
use gx_state::event::mana as unit;

/// Whether some mana ability of `seat` has a cost a tapped permanent can pay: it takes
/// another by no tap, or gives up its own source without `{T}` (CR 118.3, 701.21a).
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn takes_tapped<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    let (prog, mut found) = (cx.env.derive.prog, false);
    walk(cx, seat, true, true, |cx, slot, want| {
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        found |= (0..64u8).filter(|i| want >> i & 1 != 0).any(|i| {
            plain::ability_in(cx, at, slot, i).is_some_and(|(ab, _)| {
                ab.mana && (takes_untapped(&ab) || (!ab.tap && costs::removes_self(&ab)))
            })
        });
        Ok(!found)
    })?;
    Ok(found)
}

/// Of the abilities `open` of the permanent in `slot` (its face `at`), which all give the
/// source up, those `total` stays payable after when some tap cost of another source takes
/// another permanent than the walk gave it, or may stay payable for all the walks show.
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn again<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, at, mut open): (u16, Option<(u16, u8)>, u64),
    bar: &Bar,
    (total, admit): (&WidePips, u128),
) -> Result<u64, StepError> {
    let mut live = 0u64;
    while open != 0 {
        // The abilities that pay the same life share their walks (CR 119.4), if all of them
        // leave the source tapped or all of them take it away (CR 701.21a).
        let (mut group, mut same, mut left) = (0u64, None, open);
        while left != 0 && (group.count_ones() as usize) < PEERS {
            let i = left.trailing_zeros() as u8;
            left &= left - 1;
            let cost = plain::ability_in(cx, at, slot, i)
                .map(|(ab, _)| (life_cost(&ab), after_use::uses_up(cx, slot, &ab)));
            if let Some(cost) = cost
                && *same.get_or_insert(cost) == cost
            {
                group |= 1u64 << i;
            }
        }
        let Some((life, gone)) = same else { break };
        open &= !group;
        // What `{T}` alone gives up is tapped and still there: another cost can sacrifice
        // it (CR 118.3, 701.21a). Engine point (wrong): it is gone.
        let stays = !gone && !gx_state::mutant::on("pay-window-tapped-source-is-gone");
        let (tapped, mut lost) = after(Some(slot), [None; TAP_SET_MAX], bar);
        let gone = gone && !gx_state::mutant::on("pay-window-gone-source-only-tapped");
        if let Some(w) = lost.get_mut(usize::from(slot) / 32) {
            *w |= u32::from(gone) << (slot % 32);
        }
        let skip = Tapped([bar.reserved(), (!stays).then_some(slot)], &tapped);
        let how = (skip, Some(&lost), bar.outer_reserved());
        let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
        try_potential_into_without_life(
            cx,
            seat,
            how,
            bar.spends(life),
            (&mut s, Some(&mut met), None),
        )?;
        let (made, m) = made_by(cx, seat, (slot, at, group), true)?;
        let (made, mut rest) = (made.get(..m).unwrap_or(&[]), group);
        // A walk can count a tap cost short, and no pairing then shows it: what the costs may add
        // at most says what stays open (`more`). It takes one walk, a pairing two for each permanent:
        // so it is asked first, and a pairing only of what it refuses.
        let bound = !gx_state::mutant::on("pay-window-short-walk-unsaid");
        if !strike(made, &mut rest, &s, (total, admit)) && bound {
            let more = More::of(cx, seat, bar)?;
            rest &= !more.may_pay(cx, (seat, life, bar), (&tapped, &lost), (&s, rest), |s| {
                (made.iter().filter(|a| a.pays(s, total, admit))).fold(0, |m, a| m | a.bit)
            })?;
        }
        if rest != 0 {
            pays_for_taps(
                cx,
                (seat, how.0, how.1, how.2),
                bar.spends(life),
                &met,
                &mut |s| strike(made, &mut rest, s, (total, admit)),
            )?;
        }
        live |= group & !rest;
    }
    Ok(live)
}
