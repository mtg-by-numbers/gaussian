//! `gx-core::control::activate::afford`: whether a seat can pay an
//! ability's mana cost, from its pool or from the mana its sources could
//! still add (CR 602.2b, 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A cast lists when the pool plus the mana abilities the seat could still
//! activate pay its total; an activation is listed by the same test
//! (CR 602.2b applies 601.2b to 601.2i to activation). The potential is
//! computed once per [`Afford`] and only when an ability's mana cost is
//! more than the pool pays; an ability with `{T}` whose source is itself a
//! mana source gets its own potential less that source, since a source
//! tapped for mana cannot then pay `{T}` (CR 601.2h, 602.5a).

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Ctx, GameStore, SLOT_WORDS, StepError, costs, try_controlled, try_potential_into,
    try_potential_into_without,
};
use crate::mana::{self, Supply};

/// One listing's cached potential: stack only, filled in place on first use so
/// callers whose abilities need no potential never zero `Supply::flex`.
pub(super) struct Afford {
    pot: Option<Supply>,
}

impl Afford {
    /// An empty cache: no potential computed yet.
    pub(super) const fn new() -> Self {
        Self { pot: None }
    }
}

/// Whether `seat` pays `ab`'s mana cost for the permanent in `slot`: the
/// pool pays it (today's test, first); else, for a non-mana ability only,
/// the seat's potential pays it (a mana ability's mana cost is paid from the
/// pool alone: paying it would need a window inside a window).
#[inline]
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if ab.cost == [0; 8] {
        return Ok(true);
    }
    pays_non_zero(cx, seat, slot, ab, af)
}

#[cold]
#[inline(never)]
fn pays_non_zero<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    // No restricted mana in the program: the mask is the constant 0.
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    pays_with_admit(cx, seat, slot, ab, af, admit)
}

/// [`pays`] with the payment's restricted-mana `admit` mask given: a
/// cost-only frame (CR 116.2b, 118.12, 708.7) is no activated ability, so it
/// passes 0 and ability-only restrictions never admit a unit for it.
pub(super) fn pays_with_admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
    admit: u128,
) -> Result<bool, StepError> {
    // The locked total's reduction (CR 601.2f, 118.7): counted here so the
    // pool test, the potential and the window all read one number.
    let t = if ab.costs.is_empty() {
        ab.cost
    } else {
        costs::reduce::cost(cx, seat, slot, ab)
    };
    let cells = mana::pool(cx.g, seat);
    let own = if admit == 0 {
        mana::plan(&cells, &t, 0).is_some()
    } else {
        mana::plan(&cells, &t, admit).is_some()
    };
    if own {
        return Ok(true);
    }
    if ab.mana {
        return Ok(false);
    }
    // A source its own `{T}` needs, or one a chosen cost leg needs as a
    // candidate (CR 601.2h, 602.2b), is left out of the potential.
    let lost = costs::lost(cx, seat, slot, ab)?;
    let reserved = (ab.tap && is_source(cx, seat, slot)?).then_some(slot);
    if reserved.is_some() || lost.is_some() {
        let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
        try_potential_into_without(cx, seat, ([reserved, None], lost.as_ref()), &mut s)?;
        return Ok(mana::pays(&s, &t, admit));
    }
    let pot = match af.pot.as_ref() {
        Some(pot) => pot,
        None => {
            let pot = af.pot.insert(Supply::of([0; gx_state::event::mana::CELLS]));
            try_potential_into(cx, seat, pot)?;
            pot
        }
    };
    Ok(mana::pays(pot, &t, admit))
}

/// Whether the permanent in `slot` is one of `seat`'s mana sources.
fn is_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    let set: [u32; SLOT_WORDS] = try_controlled(cx, seat, true)?;
    Ok(set
        .get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0))
}
