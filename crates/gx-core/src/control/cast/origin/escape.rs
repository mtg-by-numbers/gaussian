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
use gx_prog::spell::{Leg, Pips, Spell};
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
use crate::control::activate::SLOT_WORDS;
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
    let unmarked = |c: Casting| {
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
fn record(prog: &dyn Program, card: u16, face: u8) -> Option<Casting> {
    chars::casting_active(prog, card, face)
        .find(|c| c.legged() && !c.disturb())
        .copied()
}

/// The mana the escape cast costs (CR 118.9: it replaces the mana cost).
pub(super) fn cost(prog: &dyn Program, card: u16, face: u8, spell: &Spell<'_>) -> Option<Pips> {
    let c = record(prog, card, face)?;
    // The wrong engine (point `escape-printed-cost`) pays the printed cost.
    Some(if gx_state::mutant::on("escape-printed-cost") {
        spell.cost
    } else {
        c.pips
    })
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
    let (Some(mut spell), Some(rec)) = (prog.spell(card, 0), record(prog, card, 0)) else {
        return Ok(false);
    };
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    if rec.mayhem() && !crate::marks::discarded(cx.g, o.to_u32()) {
        return Ok(false);
    }
    let have = costs::count(cx, o, seat, &rec.alt)?;
    let yard = rec.alt.kind == spell_legs::EXILE_FROM_GRAVEYARD;
    // The cards still to come, walked once and only for an exile leg.
    let mut come = None;
    let short = have < rec.alt.n && !short_now_enough_later(cx, seat, &rec, have, &mut come)?;
    // The cost of a mana ability can put other cards there too. Whether one payment makes enough of
    // them is for the judge alone to say (CR 601.2g, 601.2h).
    if short && !(yard && judged(cx, seat)?) {
        return Ok(false);
    }
    spell.cost = rec.pips;
    spell.x = 0;
    // CR 601.2h, 118.3: a card the escape cost exiles pays no mana ability's
    // exile too, so the mana test holds `n` of those cards back, less the
    // cards a mana ability's own sacrifice puts there first (CR 601.2g).
    let mut leans = false;
    if yard {
        let come = match come {
            Some(c) => c,
            None => crate::control::activate::to_come(cx, seat)?,
        };
        leans = come != 0;
        let mut among = [0u32; SLOT_WORDS];
        costs::each(cx, o, seat, &rec.alt, |c| {
            if let Some(w) = among.get_mut(usize::from(c.slot) / 32) {
                *w |= 1 << (c.slot % 32);
            }
            true
        })?;
        memo.reserve(slot, among, rec.alt.n.saturating_sub(come));
    }
    if !unasked() {
        memo.way = Some(Way::Yard(FACE, YARD));
    }
    // The source of a card to come can be the one that another cost taps, or that adds another colour
    // instead: with it counted the walk's yes is a guess, and the judge's no ends it.
    let ok = printed_testable(cx, seat, (slot, card), &spell, memo, false, 0).map(|ok| {
        ok && if short {
            memo.asks(cx, (seat, slot, 0), None)
        } else {
            !leans || !memo.denied(cx, (seat, slot))
        }
    });
    memo.way = None;
    memo.release();
    ok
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
    Ok(!counted && !now_only() && !unasked() && crate::control::activate::buries(cx, seat)?)
}

/// Engine point (wrong): only the cards in the graveyard now are counted, and nobody is asked.
fn now_only() -> bool {
    gx_state::mutant::on("escape-count-ignores-cards-to-come")
}

/// Engine point (wrong): the walk alone says what an escape cost can be paid with.
fn unasked() -> bool {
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
    rec: &Casting,
    have: u16,
    come: &mut Option<u16>,
) -> Result<bool, StepError> {
    if !rec.escape() || rec.alt.kind != spell_legs::EXILE_FROM_GRAVEYARD || now_only() {
        return Ok(false);
    }
    let c = crate::control::activate::to_come(cx, seat)?;
    *come = Some(c);
    Ok(have.saturating_add(c) >= rec.alt.n)
}
