//! `gx-core::control::cast::origin::escape`: casting a card with escape from
//! its owner's graveyard (CR 702.138a, 601.2b, 601.2h, 118.9).
//!
//! Escape is a static ability functioning in the graveyard: the owner may cast
//! the card from there for the escape cost, mana and the exile of other cards
//! of that graveyard. Like [`super::jumpstart`] the operand is `(FACE, YARD)`,
//! rewritten by [`begin`] to face 0 with cast-as mode [`CAST_AS`], so stage
//! `COSTS` pays the exile leg only for this cast. Unlike it, the spell is not
//! exiled afterwards, and `COMMIT` designates the cast as an alternative-cost
//! one, which is what a permanent that "escaped" is read from (CR 702.138b).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::Casting;
use gx_prog::spell::{Leg, Spell};
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::Program;

use super::super::Way;
use super::super::costs;
use super::{Listing, YARD, printed_testable};
use crate::control::activate::{self, SLOT_WORDS};
use crate::control::{Ctx, GameStore, StepError};

/// The cast-as mode of a spell cast with escape (CR 702.138a).
pub const CAST_AS: u8 = 25;

/// Face nibble marking a [`YARD`] cast operand as an escape cast (jump-start's
/// is 2).
pub(super) const FACE: u8 = 3;

/// Rewrites `(FACE, YARD)` into printed face `0` with cast-as mode
/// [`CAST_AS`]; leaves every other pair unchanged.
pub(in crate::control) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == YARD && face == FACE {
        (0, CAST_AS)
    } else {
        (face, cast_as)
    }
}

/// Whether stack object `o` was cast with escape, so `COMMIT` designates it
/// (CR 702.138b).
pub(in crate::control::cast) fn cast_with<G: GameStore>(
    g: &mut G,
    prog: &dyn Program,
    o: ObjRef,
) -> bool {
    let Some(s) = g.regions().slots.get(usize::from(o.slot)) else {
        return false;
    };
    // CR 601.3, 118.9: a graveyard cast for a cost of its own is no escape. A mayhem cost is
    // designated as an alternative one all the same (CR 702.187b): "if its mayhem cost was paid".
    // Engine point (CR 702.187b): wrong, that cost leaves no mark.
    let unmarked = |c: &Casting| {
        c.yard_cost() && (!c.mayhem() || gx_state::mutant::on("mayhem-cost-not-marked"))
    };
    if s.cast_as == CAST_AS && record(prog, s.card, s.face).is_some_and(unmarked) {
        return false;
    }
    // Wrong engines: `escape-not-marked` never designates the cast;
    // `escape-marked-from-hand` designates a cast from the hand too.
    (s.cast_as == CAST_AS && !gx_state::mutant::on("escape-not-marked"))
        || (s.cast_as != CAST_AS && gx_state::mutant::on("escape-marked-from-hand"))
}

/// The face's escape record, or its graveyard cast for a cost of mana and one
/// other part, if its permission is active (CR 702.138a, 601.3, 118.9).
pub(super) fn record(prog: &dyn Program, card: u16, face: u8) -> Option<&Casting> {
    chars::casting_active(prog, card, face).find(|c| c.legged() && !c.disturb() && !c.beside())
}

/// The exile leg for `slot` when cast with escape (CR 702.138a, 406.2).
pub(in crate::control::cast) fn leg<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
) -> Option<Leg> {
    let (card, face, as_) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face, s.cast_as))?;
    // The wrong engine (point `escape-no-exile`) exiles no card.
    if as_ != CAST_AS || gx_state::mutant::on("escape-no-exile") {
        return None;
    }
    // CR 702.187b: a mayhem cost is mana alone.
    record(prog, card, face)
        .filter(|c| !c.mayhem())
        .map(|c| c.alt)
}

/// The second part ([`Casting::beside`]), that is no mana, of what the spell in `slot` costs where it was cast from its owner's graveyard
/// for more than its own cost (CR 118.8, 601.2h).
pub(in crate::control::cast) fn second<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
) -> Option<Leg> {
    let s = g.regions().slots.get(usize::from(slot))?;
    if s.cast_as != CAST_AS {
        return None;
    }
    let recs = prog.casting(s.card, s.face);
    recs.iter().find(|c| c.beside()).map(|c| c.alt)
}

/// Whether `seat` may cast the graveyard card `(slot, card)` with escape now:
/// the cast's tests pass at the escape cost, and the graveyard holds enough
/// other cards to exile (CR 702.138a, 118.6, 601.2b, 601.2f, 601.2g).
pub(super) fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (Some(spell), Some(rec)) = (prog.spell(card, 0), record(prog, card, 0)) else {
        return Ok(false);
    };
    if rec.mayhem() {
        let inc = (cx.g.regions().slots.get(usize::from(slot))).map_or(0, |s| s.incarnation);
        let o = ObjRef {
            slot,
            incarnation: inc,
        };
        if !crate::marks::discarded(cx.g, o.to_u32()) {
            return Ok(false);
        }
    }
    let spell = rec.price(spell);
    let way = (FACE, YARD);
    let (id, one) = ((slot, card, 0), (&spell, &rec.alt));
    let ok = castable_as(cx, seat, id, one, way, rec.escape(), memo)?;
    // CR 118.3, 601.2g: both parts and the mana can want the same thing, and a mana ability can give the life that is
    // wanting, so the search says. Engine point (wrong): the card is listed by the first part alone.
    let second = prog.casting(card, 0).iter().any(Casting::beside);
    if !ok || !second || unasked() || gx_state::mutant::on("yard-cost-second-part-unasked") {
        return Ok(ok);
    }
    memo.way = Some(Way::Yard(way.0, way.1));
    let lost = memo.denied(cx, (seat, slot, 0));
    memo.way = None;
    Ok(!lost)
}

/// Whether `seat` may cast face `face` of the graveyard card `(slot, card)` for the cost in `spell` and the
/// part `leg`, listed as `way` (CR 601.2b, 601.2f, 601.2g). With `any` the part takes any other card, as escape's
/// does, and what the cost itself puts into the graveyard first counts for it (CR 601.2h).
pub(super) fn castable_as<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    (spell, leg): (&Spell<'_>, &Leg),
    way: (u8, u8),
    any: bool,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    let (more, less) = beside(cx, (o, face), seat, any)?;
    // The count ends at the number a part asks for, so it is asked for what the other part takes too.
    let both = Leg {
        n: leg.n.saturating_add(less),
        ..*leg
    };
    // CR 118.3: a part that takes a total is asked for all of it at once.
    let have = if leg.part().among() {
        let there = costs::enough(cx, (o, seat), leg, leg.n)?;
        if there { leg.n } else { 0 }
    } else {
        costs::count(cx, o, seat, &both)?.saturating_sub(less) + more
    };
    let yard = leg.kind == spell_legs::EXILE_FROM_GRAVEYARD;
    // The cards still to come, walked once and only for an exile leg.
    let mut come = None;
    let short = have < leg.n && !(any && short_now_enough_later(cx, seat, leg, have, &mut come)?);
    // The cost of a mana ability can put other cards there too. Whether one payment makes enough of
    // them is for the judge alone to say (CR 601.2g, 601.2h).
    if short && !(yard && judged(cx, seat)?) {
        return Ok(false);
    }
    // CR 601.2h, 118.3: a card the escape cost exiles pays no mana ability's
    // exile too, so the mana test holds `n` of those cards back, less the
    // cards a mana ability's own sacrifice puts there first (CR 601.2g).
    // CR 601.2g: a permanent given up for mana takes its counters along, which the walk does not see.
    let mut leans = leg.part().among();
    if yard {
        let come = match come {
            Some(c) => c,
            None => activate::to_come(cx, seat)?,
        };
        leans = come != 0;
        let mut among = [0u32; SLOT_WORDS];
        costs::each(cx, o, seat, leg, |c| {
            if let Some(w) = among.get_mut(usize::from(c.slot) / 32) {
                *w |= 1 << (c.slot % 32);
            }
            true
        })?;
        let keep = (leg.n + less).saturating_sub(come).saturating_sub(more);
        memo.reserve(slot, among, keep);
    }
    if !unasked() {
        memo.way = Some(Way::Yard(way.0, way.1));
    }
    // The source of a card to come can be the one that another cost taps, or that adds another colour
    // instead: with it counted the walk's yes is a guess, and the judge's no ends it.
    let printed = way.1 != YARD;
    let ok = printed_testable(cx, seat, (slot, card), spell, memo, printed, face).map(|ok| {
        ok && if short {
            memo.asks(cx, (seat, slot, face), None)
        } else {
            !leans || !memo.denied(cx, (seat, slot, 0))
        }
    });
    memo.way = None;
    memo.release();
    ok
}

/// What the additional cost of face `face` of `o` does to the cards that escape can exile, as it is paid first:
/// how many it puts into the graveyard, and how many it takes from there (CR 118.8, 601.2h).
fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, face): (ObjRef, u8),
    seat: u8,
    any: bool,
) -> Result<(u16, u16), StepError> {
    use gx_prog::part::{To, from};
    let own = super::super::required_cost::additional_leg(cx.env.derive.prog, cx.g, o.slot, face);
    let Some(l) = own.filter(|_| any && !gx_state::mutant::on("escape-counts-no-cost-beside"))
    else {
        return Ok((0, 0));
    };
    let p = l.part();
    if p.draws(from::YARD) {
        return Ok((0, l.picks()));
    }
    if !matches!(p.to, To::Discarded | To::Sacrificed) || !p.picked() {
        return Ok((0, 0));
    }
    // Only a card of the player's own that nothing sends elsewhere goes to that graveyard (CR 111.7, 400.3,
    // 614.6). Engine point: wrong, a replacement is not asked.
    let fits = costs::fitting(cx, (o, seat), &l)?;
    let moves = !gx_state::mutant::on("escape-counts-cards-sent-elsewhere")
        && activate::zone_moves_replaced(cx)?;
    let (mut n, most) = (0, l.picks());
    for (i, w) in fits.iter().enumerate() {
        let mut w = *w;
        while w != 0 && n < most {
            let slot = (i * 32) as u16 + w.trailing_zeros() as u16;
            w &= w - 1;
            n += u16::from(activate::falls(cx, (seat, slot), moves));
        }
    }
    Ok((n, 0))
}

/// Whether a cast short of graveyard cards is one to ask the judge about: some mana ability of `seat`
/// has a cost that could put a card there.
#[cold]
#[inline(never)]
fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point (wrong): only sources that give themselves up are counted.
    let counted = gx_state::mutant::on("escape-short-count-ends-it");
    Ok(!counted && !now_only() && !unasked() && activate::buries(cx, seat)?)
}

/// Engine point (wrong): only the cards in the graveyard now are counted, and nobody is asked.
fn now_only() -> bool {
    gx_state::mutant::on("escape-count-ignores-cards-to-come")
}

/// Engine point (wrong): the walk alone says what an escape cost can be paid with.
pub(super) fn unasked() -> bool {
    gx_state::mutant::on("escape-cast-judge-unasked")
}

/// Whether escape's exile, `have` graveyard cards short of its count now, is
/// met once the cards a mana ability's own sacrifice puts there are counted
/// (`to_come`, stored in `come`): mana abilities are activated before costs
/// are paid, so those cards are there to exile (CR 601.2g-h, 702.138a). Only
/// escape's leg, which takes any other card; a graveyard cost of its own may
/// take only some, so it counts the cards there now. Cold: only a short count
/// runs it.
#[cold]
#[inline(never)]
fn short_now_enough_later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    leg: &Leg,
    have: u16,
    come: &mut Option<u16>,
) -> Result<bool, StepError> {
    if leg.kind != spell_legs::EXILE_FROM_GRAVEYARD || now_only() {
        return Ok(false);
    }
    let c = activate::to_come(cx, seat)?;
    *come = Some(c);
    Ok(have.saturating_add(c) >= leg.n)
}
