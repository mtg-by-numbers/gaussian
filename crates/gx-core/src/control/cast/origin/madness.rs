//! `gx-core::control::cast::origin::madness`: the cast a madness trigger makes
//! (CR 702.35a, 702.35b): its owner casts the exiled card by paying its
//! madness cost rather than its mana cost, an alternative cost (CR 118.9).
//!
//! [`payable`] is the test `cast::begin_resolving_madness` makes before it
//! pushes the `Cast` frame (05 "no dead end"): the printed cast's tests
//! ([`super::printed_testable`]) with the madness cost in place of the mana
//! cost and no timing test, since the card is cast while the trigger resolves
//! (CR 608.2g): legendary instants and sorceries (CR 205.4e), a legal candidate
//! for every target (CR 601.2c) and a total payable under the battlefield's
//! cost modifiers (CR 601.2f, 601.2g). [`cost`] is the cost stage `TOTAL` locks
//! for a spell whose cast-as mode is [`super::MADNESS`] (`origin::base`).
//!
//! Cost: cold; reached only by a madness trigger's cast.

use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{UNCASTABLE, required_cost};
use crate::control::{Ctx, GameStore, StepError};

/// The madness cost stage `TOTAL` locks for face `face` of card `card`
/// (CR 702.35b, 118.9); `None` (unpayable) when the face has none.
pub(super) fn cost(
    prog: &dyn gx_view::derive::Program,
    card: u16,
    face: u8,
    spell: &Spell<'_>,
) -> Option<Pips> {
    // The wrong engine (scoped point `MadnessPaysManaCost`) locks the mana cost.
    if gx_state::mutant::on("madness-pays-mana-cost") {
        return Some(spell.cost);
    }
    prog.madness_cost(card, face)
}

/// Whether `seat` can cast face `face` of the card in `slot` for its madness
/// cost now (CR 702.35a, 608.2g): see the module doc.
pub(in crate::control::cast) fn payable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    face: u8,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
        return Ok(false);
    };
    let (Some(c), Some(mut spell)) = (prog.madness_cost(card, face), prog.spell(card, face)) else {
        return Ok(false);
    };
    // CR 305.9: a land card is never cast.
    if prog.face(card, face).types & UNCASTABLE != 0 {
        return Ok(false);
    }
    spell.cost = cost(prog, card, face, &spell).unwrap_or(c);
    spell.timing = Timing::Instant;
    let mut own = None;
    if cx.env.has_casting && !required_cost::listed(cx, (seat, slot, face), &spell, &mut own)? {
        return Ok(false);
    }
    let spell = own.unwrap_or(spell);
    super::testable(cx, seat, (slot, card), &spell, false, face)
}
