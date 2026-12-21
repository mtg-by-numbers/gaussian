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
//! rules allow, so this lists only what may be paid (#6405, #6588). So too
//! when a sacrifice leg, which takes from what the legs read before it left,
//! met a permanent taken or wanted otherwise (`Met::sacs`, CR 118.3, 701.21a):
//! each such permanent is also passed by the first sacrifice leg to meet it (#6403).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::Buffer;

use super::{Alt, Extra, Met, SkipSlots, try_potential_into_without_life};
use crate::control::activate::bar::Lost;
use crate::control::activate::bits;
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
    pays_with(cx, (seat, skip, None, None), extra, (t, admit))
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
            || pays_for_taps(cx, (seat, skip, None, None), (t, admit, 0), met)?,
    )
}

/// Whether `seat` pays `t` under `admit` with a walk where one permanent a
/// mana ability's leg looked at in `met`'s walk chooses otherwise, under the
/// caller's `skip`, `lost` and `outer` and with `energy` spent (module doc):
/// first its own mana is left out and any leg may take it, then no other
/// source's leg taps or sacrifices it and it makes its own (CR 605.3a, 118.3,
/// 601.2g); one a sacrifice leg contested is also passed, its mana made, by
/// the first sacrifice leg to meet it. Nothing when `met`'s walk
/// claimed for no ability with a tap leg and no sacrifice leg contested it,
/// or when "tapped for mana" triggers added mana (that walk reads the sources
/// again, CR 106.12a; [`Met::alts`]).
#[cold]
#[inline(never)]
pub(crate) fn pays_for_taps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip, lost, outer): (u8, S, Option<&Lost>, Option<u16>),
    (t, admit, energy): (&gx_prog::spell::Pips, u128, u32),
    met: &Met,
) -> Result<bool, StepError>
where
    S: SkipSlots,
{
    // Engine point (CR 605.3a, 601.2g): the walk for every payment decides.
    if gx_state::mutant::LIVE && gx_state::mutant::on("tap-alt-never-walked") {
        return Ok(false);
    }
    let Some(seen) = met.alts() else {
        return Ok(false);
    };
    // Engine point (CR 601.2g, 118.3): what a sacrifice leg took first stays its.
    let sacs = met.sacs() && !gx_state::mutant::on("sac-alt-never-walked");
    let mut tried = 0;
    for c in bits(seen) {
        let mana = act_sets::has_mana(&cx.d.view(), usize::from(c));
        if skip.skipped(c) || !(mana || sacs) {
            continue;
        }
        // Engine point (CR 605.3a): the permanent a tap leg may take also
        // makes its own mana.
        let keeps = gx_state::mutant::LIVE && gx_state::mutant::on("tap-alt-fodder-keeps-mana");
        let own = Also(skip, if keeps { u16::MAX } else { c });
        // A helper whose units the pairing trades (`legs::reads`) is its to
        // take, unless a sacrifice leg contested the walk.
        let paired = !mana || (!sacs && super::legs::reads(cx, seat, c)?);
        let (keep, pass) = (if mana { Alt::Keep(c) } else { Alt::Pass(c) }, mana && sacs);
        let walks = [
            (!paired, own, Alt::Fodder(c)),
            (true, Also(skip, u16::MAX), keep),
        ];
        let pass = (pass, Also(skip, u16::MAX), Alt::Pass(c));
        for (on, s, alt) in walks.into_iter().chain([pass]) {
            if on && pays_with(cx, (seat, s, lost, outer), walk(alt, energy), (t, admit))? {
                return Ok(true);
            }
        }
        tried += 1;
        if tried == TRIED {
            break;
        }
    }
    Ok(false)
}

/// Whether the supply of a walk from `extra` under `skip`, `lost` and `outer`
/// pays `t` under `admit`.
fn pays_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S: SkipSlots>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, skip, lost, outer): (u8, S, Option<&Lost>, Option<u16>),
    extra: Extra,
    (t, admit): (&gx_prog::spell::Pips, u128),
) -> Result<bool, StepError> {
    let mut s = Supply::of([0; unit::CELLS]);
    try_potential_into_without_life(cx, seat, (skip, lost, outer), extra, (&mut s, None, None))?;
    Ok(mana::pays(&s, t, admit))
}

/// The walk where one permanent chooses otherwise (`Budget::alt`), with
/// `energy` spent.
fn walk(alt: Alt, energy: u32) -> Extra {
    Extra {
        life: 0,
        energy,
        only: None,
        alt: Some(alt),
    }
}
