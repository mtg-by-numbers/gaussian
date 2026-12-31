//! `gx-core::control::activate::afford::less`: the potential less the sources
//! an activation cannot tap for mana (CR 601.2h, 602.2b, 602.5a): read off the full
//! potential where that is exact, else by a second walk over the seat's sources.

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::{Buffer, ViewId};

use crate::control::activate::potential::{
    MultiShape, SlotMana, coupled, manatrig, shares, slot_mana, unmerge_unit,
};
use crate::control::activate::{
    Ctx, GameStore, Met, SLOT_WORDS, StepError, ability_of, bar::Lost, mana_mask,
    try_potential_into_without_life,
};
use crate::mana::Supply;

/// `seat`'s potential with the `reserved` slots and the sacrifice abilities of
/// `lost` left out, written into `s`: every mana source of the seat is visited.
#[inline(never)]
pub(super) fn walk_less<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    without: ([Option<u16>; 2], Option<&Lost>, Option<super::costs::Outer>),
    s: &mut Supply,
) -> Result<(), StepError> {
    try_potential_into_without_life(cx, seat, without, (0, 0), (s, None, None))
}

/// What `pays` answers of the supply [`walk_less`] would write, without the
/// walk; `None` when only the walk tells. `pot` is the full potential (`exact`:
/// it holds every unit, and then it pays), and `met` what its walk met.
///
/// # Why it is exact
///
/// The walk less some slots differs from the full one where it comes to such a
/// slot: as a mana source, or as something a mana ability's cost leg may pay with
/// ([`Met::took`]; a "tapped for mana" trigger adds only what its own legs
/// looked at). With none of them either, both walks take the same steps and
/// the supply is `pot`, built short or not.
///
/// With one slot left out that is a source, no leg looked at it, and none of its
/// abilities takes a thing sources share ([`shares`]: life or an object). Then the
/// other sources find the same things to take with it and without it, and
/// the supply is `pot` less what that source added. A source that cannot be taken
/// out as one unit or one bucket is left to the walk.
#[inline(never)]
pub(super) fn known<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (reserved, lost): (Option<u16>, Option<&Lost>),
    (pot, met, exact): (&Supply, &Met, bool),
    pays: impl Fn(&Supply) -> bool,
) -> Result<Option<bool>, StepError> {
    let mut gone = [0u32; SLOT_WORDS];
    if let Some(l) = lost {
        let (a, b) = l.split_at(SLOT_WORDS);
        for (g, (a, b)) in gone.iter_mut().zip(a.iter().zip(b)) {
            *g = a | b;
        }
    }
    if let Some(s) = reserved
        && let Some(w) = gone.get_mut(usize::from(s) / 32)
    {
        *w |= 1 << (s % 32);
    }
    cx.pull(ViewId::SbaCand)?;
    let v = cx.d.view();
    let sources = act_sets::walked(&v, usize::from(seat), true);
    let is_source = gone
        .iter()
        .enumerate()
        .any(|(k, &g)| g != 0 && g & sources.word(k) != 0);
    if !is_source {
        // Both walks take the same steps, so the supply is the same one: a `pot`
        // built short is asked, an exact one is known to pay.
        return Ok((!met.took(&gone)).then(|| exact || pays(pot)));
    }
    if !exact || gone.iter().map(|w| w.count_ones()).sum::<u32>() != 1 || met.took(&gone) {
        return Ok(None);
    }
    let Some(slot) = reserved else {
        return Ok(None);
    };
    Ok(without(cx, seat, slot, (pot, met))?.map(|s| pays(&s)))
}

/// The exact potential `pot` less the one source in `slot`, taken out as its unit
/// (and what the "tapped for mana" rows added for it), when that is all the walk
/// without it would change; `None` when only the walk tells.
fn without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (pot, met): (&Supply, &Met),
) -> Result<Option<Supply>, StepError> {
    let (prog, mut want) = (cx.env.derive.prog, mana_mask(cx, slot)?);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        // A coupled entry of `pot` stays as it is unless it is this source's own.
        if ability_of(cx.g, &*cx.d, prog, slot, i)
            .is_none_or(|ab| shares(&ab) || (pot.coupled.len != 0 && coupled::shaped(&ab)))
        {
            return Ok(None);
        }
    }
    let (mut s, flex) = (*pot, cx.env.derive.prog.features().flex_mana);
    let out = match slot_mana(cx, seat, slot, u128::MAX)? {
        SlotMana::None => false,
        SlotMana::SingleFixed { key } => unmerge_unit(&mut s.cells, key),
        // A program without flexible sources takes a source's first free ability
        // alone, where `slot_mana` reads them all.
        _ if !flex => false,
        SlotMana::SingleFlex { key, mask } => s.flex.remove_one(key, mask),
        SlotMana::Multi(MultiShape::Other) => false,
        SlotMana::Multi(shape) => shape.take_out(&mut s),
    };
    if !out {
        return Ok(None);
    }
    if met.triggers {
        // What the "tapped for mana" rows added for this source goes with it.
        let Some(alone) = manatrig::alone(cx, seat, slot)? else {
            return Ok(None);
        };
        for w in alone {
            if !(0..unit::count(w)).all(|_| unmerge_unit(&mut s.cells, unit::key_of(w))) {
                return Ok(None);
            }
        }
    }
    Ok(Some(s))
}

#[cfg(test)]
mod tests;
