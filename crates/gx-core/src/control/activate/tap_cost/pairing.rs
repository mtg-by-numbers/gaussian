//! `gx-core::control::activate::tap_cost::pairing`: the payment window's second look at
//! the abilities of a source whose total the first supply does not pay, where another
//! source's cost taps a permanent (CR 601.2g, 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "A tap
//! gives up the source's other abilities".
//!
//! A supply walk pairs a tap cost with a permanent before it knows the total, maybe with
//! one that makes a colour the total needs while another would do. So "the supply does
//! not pay" is no proof there: each permanent chooses the other way in turn
//! ([`pays_for_taps`]). Every supply it asks is one the rules allow, so what it finds
//! can be paid. Where they too fail, a walk may still have counted a tap cost short: then
//! the bound of [`More`] decides, from above, so in doubt the ability stays listed.

use super::super::potential::{life_cost, pays_for_taps};
use super::super::{Met, plain, try_potential_into_without_life};
use super::another::{PEERS, after, made_by, strike};
use super::more::More;
use super::*;
use crate::mana::Supply;
use gx_state::event::mana as unit;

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
    let (prog, mut live) = (cx.env.derive.prog, 0u64);
    let skip = [Some(slot), bar.reserved()];
    let who = (seat, skip, bar.lost.as_ref(), bar.outer_reserved());
    while open != 0 {
        // The abilities that pay the same life share their walks (CR 119.4), if all of them
        // leave the source tapped or all of them take it away (CR 701.21a).
        let (mut group, mut same, mut left) = (0u64, None, open);
        while left != 0 && (group.count_ones() as usize) < PEERS {
            let i = left.trailing_zeros() as u8;
            left &= left - 1;
            let cost = plain::ability_in(&*cx.d, prog, at, slot, i)
                .map(|(ab, _)| (life_cost(&ab), costs::removes_self(&ab)));
            if let Some(cost) = cost
                && *same.get_or_insert(cost) == cost
            {
                group |= 1u64 << i;
            }
        }
        let Some((life, gone)) = same else { break };
        open &= !group;
        let (mut s, mut met) = (Supply::of([0; unit::CELLS]), Met::new());
        let how = (skip, who.2, who.3);
        try_potential_into_without_life(cx, seat, how, (life, 0), (&mut s, Some(&mut met), None))?;
        let (made, m) = made_by(cx, seat, (slot, at, group), true)?;
        let (made, mut rest) = (made.get(..m).unwrap_or(&[]), group);
        pays_for_taps(cx, who, (life, 0), &met, &mut |s| {
            strike(made, &mut rest, s, (total, admit))
        })?;
        if rest != 0 && !gx_state::mutant::on("pay-window-short-walk-unsaid") {
            // A walk can count a tap cost short, and no pairing then shows it: what the
            // costs may add at most says what stays open (`more`).
            let more = More::of(cx, seat, bar)?;
            let (tapped, mut lost) = after(Some(slot), [None; TAP_SET_MAX], bar);
            let gone = gone && !gx_state::mutant::on("pay-window-gone-source-only-tapped");
            if let Some(w) = lost.get_mut(usize::from(slot) / 32) {
                *w |= u32::from(gone) << (slot % 32);
            }
            rest &= !more.may_pay(cx, (seat, life, bar), (&tapped, &lost), (&s, rest), |s| {
                (made.iter().filter(|a| a.pays(s, total, admit))).fold(0, |m, a| m | a.bit)
            })?;
        }
        live |= group & !rest;
    }
    Ok(live)
}
