//! `gx-core::control::activate::potential::one_pay`: walks for one payment
//! alone, asked when the walk for every payment does not pay it and that walk
//! chose for some source what this payment needs otherwise (CR 601.2g, 605.3a).
//!
//! A mana ability whose cost taps another untapped permanent, beside that
//! permanent's own mana, makes one of the two: the permanent taps for its own
//! mana, or is tapped for the other's cost (CR 605.3a, 118.3). The walk for
//! every payment picks one for all of them, before any total is known, so it
//! picks by slot order and unit shape (`legs::convert`). Here each permanent a
//! leg looked at chooses the other way in turn, a walk each, and the payment
//! is asked of each supply ([`pays_for_taps`]): every supply is a payment the
//! rules allow, so this lists only what may be paid (#6405, #6588).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::limit::{self, Limit};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::Buffer;

use super::{Extra, Met, SkipSlots, try_potential_into_without_life};
use crate::control::activate::bar::Lost;
use crate::control::activate::costs::Outer;
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::{Ctx, GameStore, StepError};
use crate::mana::{self, Supply};

/// The caller's skipped slots and one more: the permanent whose own mana the
/// walk leaves out, a candidate still for every leg (`Pools::excluded`).
#[derive(Clone, Copy)]
struct Also<S>(S, u16);

impl<S: SkipSlots> SkipSlots for Also<S> {
    #[inline]
    fn skipped(&self, slot: u16) -> bool {
        self.0.skipped(slot) || self.1 == slot
    }
    #[inline]
    fn tapped(&self, slot: u16) -> bool {
        self.0.tapped(slot)
    }
}

/// Permanents [`pays_for_taps`] tries, each both ways; past them none.
const TRIED: usize = 8;

/// Whether `seat` pays `t` under `admit` with a supply walked for that one
/// payment without the cards `skip` holds back (CR 601.2a): a life-cost mana
/// ability whose unit pays none of `t` is left out and its life kept for the
/// rest (CR 119.4, 601.2g, 106.6). Asked only when the walk for every payment
/// ([`Met::life_short`]) gave some ability less life than it could use and its
/// supply does not pay `t`: its order may have spent the life on mana `t` cannot take.
#[cold]
pub(crate) fn pays_for_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip): (u8, impl SkipSlots),
    t: &gx_prog::spell::Pips,
    admit: u128,
) -> Result<bool, StepError> {
    let only = Some((*t, admit));
    let extra = Extra {
        life: 0,
        energy: 0,
        only,
        alt: None,
    };
    pays_by(cx, (seat, skip, None, None), extra, &mut |s| {
        mana::pays(s, t, admit)
    })
}

/// [`pays_for_life`] when `met`'s walk was short of life, else
/// [`pays_for_taps`] when a tap leg may choose otherwise: a payment the walk
/// for every payment `met` describes did not cover.
#[cold]
#[inline(never)]
pub(crate) fn pays_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip): (u8, impl SkipSlots),
    (t, admit): (&gx_prog::spell::Pips, u128),
    met: &Met,
) -> Result<bool, StepError> {
    Ok(
        (met.life_short && pays_for_life(cx, (seat, skip), t, admit)?)
            || pays_for_taps(cx, (seat, skip, None, None), (0, 0), met, &mut |s| {
                mana::pays(s, t, admit)
            })?,
    )
}

/// Whether `pays` holds of a walk of `seat` where one permanent a
/// mana ability's leg looked at in `met`'s walk chooses otherwise, under the
/// caller's `skip`, `lost` and `outer` and with `(life, energy)` spent (module doc):
/// first its own mana is left out and any tap leg may take it, then no other
/// source's tap leg takes it and it makes its own (CR 605.3a, 118.3, 601.2g).
/// A source `outer` lets the tap legs take is then kept from them all, in the walk
/// for every payment and in these: the first tap leg in slot order may have taken
/// it with the one helper another needs ([`Outer::untouched`], CR 601.2h).
/// No permanent chooses otherwise when `met`'s walk claimed for no ability with a
/// tap leg, or when "tapped for mana" triggers added mana (that walk reads the
/// sources again, CR 106.12a; [`Met::alts`]).
#[cold]
#[inline(never)]
pub(crate) fn pays_for_taps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip, lost, outer): (u8, S, Option<&Lost>, Option<Outer>),
    spent: (u32, u32),
    met: &Met,
    pays: &mut impl FnMut(&Supply) -> bool,
) -> Result<bool, StepError>
where
    S: SkipSlots,
{
    // Engine point (CR 605.3a, 601.2g): the walk for every payment decides.
    if gx_state::mutant::LIVE && gx_state::mutant::on("tap-alt-never-walked") {
        return Ok(false);
    }
    let seen = met.alts();
    if chooses_otherwise(cx, (seat, skip, lost, outer), spent, seen, pays)? {
        return Ok(true);
    }
    let Some(kept) = outer.and_then(|o| o.untouched(met)) else {
        return Ok(false);
    };
    let who = (seat, skip, lost, Some(kept));
    let every = Extra::from(spent);
    Ok(pays_by(cx, who, every, pays)? || chooses_otherwise(cx, who, spent, seen, pays)?)
}

/// The walks of [`pays_for_taps`] under one `outer`: each permanent of `seen` in turn.
fn chooses_otherwise<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip, lost, outer): (u8, S, Option<&Lost>, Option<Outer>),
    spent: (u32, u32),
    seen: Option<&[u32; SLOT_WORDS]>,
    pays: &mut impl FnMut(&Supply) -> bool,
) -> Result<bool, StepError>
where
    S: SkipSlots,
{
    let mut tried = 0;
    for c in seen.into_iter().flat_map(|s| bits(s)) {
        if skip.skipped(c) || skip.tapped(c) || !act_sets::has_mana(&cx.d.view(), usize::from(c)) {
            continue;
        }
        if limit::over(Limit::Tried, tried == TRIED) {
            break;
        }
        tried += 1;
        // Engine point (CR 605.3a): the permanent a tap leg may take also
        // makes its own mana.
        let keeps = gx_state::mutant::LIVE && gx_state::mutant::on("tap-alt-fodder-keeps-mana");
        let own = Also(skip, if keeps { u16::MAX } else { c });
        // A helper whose units the pairing trades (`legs::reads`) is its to take.
        let paired = super::legs::reads(cx, seat, c)?;
        if (!paired && pays_by(cx, (seat, own, lost, outer), walk(c, true, spent), pays)?)
            || pays_by(cx, (seat, skip, lost, outer), walk(c, false, spent), pays)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `pays` holds of the supply of a walk from `extra` under `skip`, `lost`
/// and `outer`.
fn pays_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S: SkipSlots>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip, lost, outer): (u8, S, Option<&Lost>, Option<Outer>),
    extra: Extra,
    pays: &mut impl FnMut(&Supply) -> bool,
) -> Result<bool, StepError> {
    let mut s = Supply::of([0; unit::CELLS]);
    try_potential_into_without_life(cx, seat, (skip, lost, outer), extra, (&mut s, None, None))?;
    Ok(pays(&s))
}

/// The walk where `c` chooses otherwise (`Budget::alt`), with `(life, energy)` spent.
fn walk(c: u16, fodder: bool, (life, energy): (u32, u32)) -> Extra {
    Extra {
        life,
        energy,
        only: None,
        alt: Some((c, fodder)),
    }
}
