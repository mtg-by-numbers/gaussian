//! `gx-core::control::activate` the ability of a cost-only frame (CR 118.12, 608.2c).
//!
//! A frame with `flag::COST_ONLY` pays a cost an instruction makes
//! (`exec::pay`) and has no ability of its own: its `ABILITY` field holds the
//! key of a synthetic cost ability, which [`ability`] reads through
//! `Program::cost_ability`: a cost (pips and parts) with no effect, never
//! listed on a face. Everything else is the activation's own: total, the
//! mana window, pay and the cost parts, under the frame's undo mark.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_prog::part::Takes;
use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;

use super::afford::Afford;
use crate::control::question::offered;
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// Whether `seat` can pay the cost a cost-only frame is about to make for
/// `slot` (Ward, a `PAY_COST`, a turn-face-up): the cost parts it names can be
/// paid and its mana cost's total is payable. A cost-only frame is no
/// activated ability, so no "only" restriction admits a unit for it; a
/// prohibition of spells does (CR 106.6, 116.2b, 118.12, 708.7).
fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if !parts_payable(cx, seat, slot, ab) {
        return comes(cx, seat, slot, ab);
    }
    let admit = crate::control::admit::cost_only(cx, (slot, ab.effect.routine), &ab.cost);
    if super::afford::pays_with_admit(cx, seat, slot, ab, af, admit)? {
        return Ok(true);
    }
    // CR 701.67a: what is tapped to help pays too.
    let Some(n) = super::stages::helps(ab) else {
        return Ok(past_the_count(cx, (seat, slot), (ab, admit), af));
    };
    // Wrong engines: nothing helps here; mana that is for abilities alone pays (CR 106.6).
    if gx_state::mutant::on("resolving-cost-takes-no-help") {
        return Ok(false);
    }
    let admit = if gx_state::mutant::on("resolving-cost-takes-mana-for-abilities") {
        crate::mana::any::BARE
    } else {
        admit
    };
    Ok(offered::asked_for(cx, seat, (ab.cost, admit, n)))
}

/// Whether the search surely says that `seat` can pay `ab`, for which the count in `af` finds no mana: asked where a
/// mana ability can give more than the count has, as for an ability (CR 118.3, 601.2g, 605.3a).
fn past_the_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (ab, admit): (&Ability<'_>, u128),
    af: &mut Afford,
) -> bool {
    // Engine point (CR 601.2g, 605.3a): wrong, a cost that no spell and no ability has is paid with counted mana alone.
    !gx_state::mutant::on("cost-made-asks-the-count-alone")
        // While a wrong engine of the count is on, the count answers alone: its scenarios test it.
        && !crate::control::question::ask::stands_down()
        && super::afford::worth(cx, at, ab, (&ab.cost, Some(admit)), af)
        && searched(cx, at, ab, admit)
}

/// What the search says of `ab`, a cost that an instruction or a special action makes ([`offered::made`]).
#[cold]
#[inline(never)]
fn searched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    admit: u128,
) -> bool {
    let was = core::mem::replace(&mut cx.env.made_cost, true);
    let said = offered::made(cx, at, ab, admit);
    cx.env.made_cost = was;
    said
}

/// Whether `seat` can pay `ab`, whose parts cannot be paid as the board is, once a mana ability has put a card into the
/// graveyard for one of them: the search says it (CR 118.12, 601.2g, 601.2h). Nobody chooses to collect evidence that
/// the graveyard does not hold as it is (CR 701.59b).
#[cold]
#[inline(never)]
fn comes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    let evidence = ab.costs.iter().any(|l| l.part().takes == Takes::Sum);
    // Engine point (CR 601.2g, 118.12): wrong, a cost made as something resolves takes what is there before its mana.
    let now = gx_state::mutant::on("resolving-cost-takes-what-is-there");
    if ab.cost == [0; 8] || evidence || now {
        return Ok(false);
    }
    let digs = ab.costs.iter().any(super::potential::digs);
    if !digs || !super::potential::buries(cx, seat)? {
        return Ok(false);
    }
    let admit = crate::control::admit::cost_only(cx, (slot, ab.effect.routine), &ab.cost);
    Ok(searched(cx, (seat, slot), ab, admit))
}

/// Whether `seat` can pay the parts of `ab`, a cost that an instruction makes: what they take is caused by what
/// resolves (CR 118.12, 608.2c).
fn parts_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    if ab.costs.is_empty() {
        return true;
    }
    let was = core::mem::replace(&mut cx.env.made_cost, true);
    let ok = super::costs::payable(cx, seat, slot, ab);
    cx.env.made_cost = was;
    ok
}

/// The most times `ab`'s energy legs can be paid by `seat`, or `None` when it
/// has none: the bound of an any-amount pick (CR 107.14, 107.1b).
pub(crate) fn energy_most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ab: &Ability<'_>,
) -> Option<u32> {
    super::costs::energy_most(cx, seat, ab.costs)
}

/// Whether `seat` has the life and the energy that `ab` takes for `units` units of the
/// amount a payment read (CR 107.14, 118.3, 118.12, 119.4).
pub(crate) fn units_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ab: &Ability<'_>,
    units: u32,
) -> bool {
    let most = super::costs::energy_most(cx, seat, ab.costs);
    // Engine point (CR 118.3): wrong, a payment of more energy than there is is offered.
    let short = most.is_some_and(|m| m < units);
    (!short || gx_state::mutant::on("energy-value-offered-short"))
        && super::costs::life::value_payable(cx, seat, ab.costs, units)
}

/// [`ready`] for a cost with hybrid or Phyrexian symbols: some assignment of
/// them pays (CR 107.4e, 602.2b, 118.3).
fn ready_flex<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if !parts_payable(cx, seat, slot, ab) {
        return comes(cx, seat, slot, ab);
    }
    if super::flex::pays(cx, seat, slot, (ab, true), af)? {
        return Ok(true);
    }
    let admit = crate::control::admit::cost_only(cx, (slot, ab.effect.routine), &ab.cost);
    Ok(past_the_count(cx, (seat, slot), (ab, admit), af))
}

/// [`ready`], or [`ready_flex`] when `ab` has a hybrid or Phyrexian symbol.
pub(crate) fn ready_any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<bool, StepError> {
    ready_in(cx, (seat, slot), ab, &mut Afford::new())
}

/// [`ready_any`] with the count of a listing.
pub(in crate::control) fn ready_in<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if is_flex(ab) {
        ready_flex(cx, seat, slot, ab, af)
    } else {
        ready(cx, seat, slot, ab, af)
    }
}

/// Whether `ab` has a hybrid or Phyrexian symbol to announce (CR 118.13).
pub(crate) fn is_flex(ab: &Ability<'_>) -> bool {
    super::flex::any(ab)
}

/// Whether a cost of `ab` takes its own source away or puts counters on it, and `src` is no longer
/// that object (CR 400.7: it left, so it is a new object): such a cost cannot
/// be paid, whoever asks (a resolving trigger whose source was exiled).
pub(crate) fn source_gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: gx_state::store::ObjRef,
    ab: &Ability<'_>,
) -> bool {
    // Engine point (CR 400.7, 118.3): wrong, counters can be put on a source that left.
    let puts = |l: &Leg| {
        l.kind == leg::ADD_COUNTERS_SELF
            && !gx_state::mutant::on("pay-puts-counters-on-gone-source")
    };
    (super::costs::removes_self(ab) || ab.costs.iter().any(puts))
        && gx_state::store::resolve(cx.g.regions().slots, src).is_none()
}

/// The slot of the source `src` for the legs of a cost-only payment, or
/// [`NO_SLOT`] when a permanent that is no longer that object is in its place
/// (CR 400.7): the same card come back is "another" permanent, and none of what
/// it has or is attached to is the source's. A source that went to a graveyard
/// or exile keeps its slot: "this card" is the card there (CR 400.7e, 406.2).
pub(crate) fn place<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: gx_state::store::ObjRef,
) -> u16 {
    let r = cx.g.regions();
    let back = r
        .slots
        .get(usize::from(src.slot))
        .is_some_and(|s| s.incarnation != src.incarnation && s.zone == zone::battlefield(r.n));
    // Engine point (CR 400.7, 109.2): wrong, "another" compares the place.
    if back && !gx_state::mutant::on("cost-another-compares-the-place") {
        NO_SLOT
    } else {
        src.slot
    }
}

/// No object's slot: every reader of [`super::costs::who`] looks its slot up
/// with `get` or compares it with a candidate's, and finds nothing.
const NO_SLOT: u16 = u16::MAX;

/// `ab` with the mana cost of its source `src` in it, when that is part of the cost (CR 118.6, 202.1);
/// `None` where such a source has none, or is gone.
#[inline]
pub(crate) fn of_source<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    src: gx_state::store::ObjRef,
    ab: Ability<'p>,
) -> Option<Ability<'p>> {
    super::source_cost::of(cx, src, ab)
}

/// The synthetic cost ability of the cost-only frame `f`.
pub(super) fn ability<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    let key = cx.read(f.at as usize + offset_of!(CastFrame, ability), 2) as u16;
    if key == crate::control::special::COST_KEY || key == crate::control::special::COST_KEY_MANA {
        return crate::control::special::cost_ability(cx, f, key);
    }
    if key == crate::control::special::suspend::COST_KEY_SUSPEND {
        return crate::control::special::suspend::cost_ability(cx, f);
    }
    if key == crate::control::special::foretell::COST_KEY_FORETELL {
        return crate::control::special::foretell::cost_ability(cx, f);
    }
    if key == crate::control::special::plot::COST_KEY_PLOT
        || key == crate::control::special::plot::COST_KEY_GIVEN_PLOT
    {
        return crate::control::special::plot::cost_ability(cx, f, key);
    }
    if key == crate::control::special::room::COST_KEY_DOOR.0
        || key == crate::control::special::room::COST_KEY_DOOR.1
    {
        return crate::control::special::room::cost_ability(cx, f, key);
    }
    if key == crate::control::special::end_effect::COST_KEY_END_EFFECT {
        return crate::control::special::end_effect::cost_ability(cx, f);
    }
    crate::trigger::keyword::ward_cost_ability(cx.env.derive.prog, key)
        .or_else(|| cx.env.derive.prog.cost_ability(key))
}
