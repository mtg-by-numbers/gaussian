//! `gx-core::control::activate::afford::spared`: whether the mana leaves an activation the
//! permanents its own cost taps (CR 118.3, 601.2h, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! "Tap an untapped creature" is paid after the mana (CR 601.2g, 601.2h). The potential walk leaves
//! out a source that the cost cannot do without. It does not see that two creatures it can each do
//! without make the mana together, nor that another source sacrifices or taps the one that is left.
//! So a yes of the count is put to the payment judge, and its certain no takes the activation off
//! the list. Where the judge does not know, the count stands; but an ability that taps its own source
//! and then gives it up ([`costs::spent`]) is listed on its certain yes alone.

use gx_prog::spell::{Ability, Leg, Pips, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::bar::{self, Lost};
use super::super::question::before;
use super::super::{
    Ctx, GameStore, Met, StepError, ability_of, bits, costs, mana_mask, try_controlled,
};
use crate::control::question::Change;
use crate::judge::Answer;

/// `ok`, whether the count pays the mana of `ab`, corrected for what its cost taps. It stands for a
/// cost that taps nothing it chooses, or that finds enough permanents no mana wants.
#[inline]
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16, &Ability<'_>),
    mana: (&Pips, u128),
    walked: (&Met, Option<&Lost>),
    ok: bool,
) -> Result<bool, StepError> {
    if !at.2.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED) {
        return Ok(ok);
    }
    judged(cx, at, mana, walked, ok)
}

#[cold]
#[inline(never)]
fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, ab): (u8, u16, &Ability<'_>),
    (total, admit): (&Pips, u128),
    walked: (&Met, Option<&Lost>),
    ok: bool,
) -> Result<bool, StepError> {
    if !ok {
        return Ok(false);
    }
    let no_me = costs::spent(cx, (seat, slot), ab);
    // The source is what the cost taps and then gives up: only a sure yes lists that.
    let alone = !no_me && costs::removes_self(ab);
    // Engine point (CR 118.3): wrong, what the cost taps is counted as mana too.
    if !alone
        && (gx_state::mutant::on("act-tap-leg-unreserved")
            || spare(cx, (seat, slot, ab), total, walked)?)
    {
        return Ok(true);
    }
    let who: costs::Who = (seat, slot, no_me, None, None);
    let said = before(cx, who, ab, (*total, admit)).map(|a| a.says(&Change::default()));
    Ok(match said {
        Ok(Answer::Yes) => true,
        Ok(Answer::No) => false,
        _ => !alone,
    })
}

/// The permanents a mana ability takes at the most for [`spare`] to count on more than that.
const FEW: u32 = 4;

/// Whether `ab`'s one leg that chooses has enough permanents whatever the mana of `total` takes:
/// so many that no mana ability of the count taps, gives up or looked at, or more than it can take
/// ([`most`]).
fn spare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, ab): (u8, u16, &Ability<'_>),
    total: &Pips,
    (met, among): (&Met, Option<&Lost>),
) -> Result<bool, StepError> {
    let mut legs = ab.costs.iter().filter(|l| costs::needs_candidates(l.kind));
    let (Some(l), None, Some(among)) = (legs.next(), legs.next(), among) else {
        return Ok(false);
    };
    // No permanent of the seat makes mana at a cost to itself, and none was looked at for one.
    if among.iter().all(|&w| w == 0) && !met.took_any() {
        return Ok(true);
    }
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let no_me = costs::spent(cx, (seat, slot), ab) || ab.tap;
    let who: costs::Who = (seat, slot, no_me, None, None);
    let units: u32 = total.iter().map(|&p| u32::from(p)).sum();
    let (mut left, mut all) = (u32::from(l.n), 0u32);
    // More than this many are not counted: enough where each unit takes up to [`FEW`].
    let enough = left + units * FEW;
    costs::each_unordered(cx, l, who, |c| {
        let wanted = met.took_slot(c) || bar::lost_bit(among, 0, c) || bar::lost_bit(among, 1, c);
        left -= u32::from(!wanted && left > 0);
        all += 1;
        left > 0 && all < enough
    });
    let over = all.saturating_sub(u32::from(l.n));
    Ok(left == 0 || (over >= units && most(cx, seat)?.is_some_and(|k| over >= units * k)))
}

/// The most permanents one mana ability of `seat` takes: its source, and what its cost taps or
/// gives up. Each adds a unit at least, so a total takes no more of them than it has units. `None`
/// where that does not hold (an ability that costs mana itself), or for a cost with no fixed number.
fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Option<u32>, StepError> {
    let mut most = 1;
    for slot in bits(&try_controlled(cx, seat, true)?) {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i) else {
                break;
            };
            let open = |l: &Leg| {
                matches!(
                    l.kind,
                    spell_legs::SACRIFICE_ALL
                        | spell_legs::SACRIFICE_X
                        | spell_legs::TAP_UNTAPPED_X
                ) || spell_legs::taps_power(l.kind)
            };
            if ab.cost != [0; 8] || ab.costs.iter().any(open) {
                return Ok(None);
            }
            let legs = ab.costs.iter().filter(|l| costs::needs_candidates(l.kind));
            most = most.max(1 + legs.map(|l| u32::from(costs::takes(l))).sum::<u32>());
        }
    }
    Ok(Some(most))
}
