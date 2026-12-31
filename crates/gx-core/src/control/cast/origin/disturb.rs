//! `gx-core::control::cast::origin::disturb`: casting a card with disturb from
//! its owner's graveyard, transformed (CR 702.146a, 712.8c, 118.9).
//!
//! The permission is a record of the front face (`Casting::disturb`); the spell
//! is the card's back face, so its operand is `(FACE, TRANSFORMED)`: every test
//! of the cast (timing, targets, prohibitions, cost modifiers) reads that face,
//! and a permanent it becomes enters with it up (CR 702.146b). The cost is the
//! record's mana alone, in place of the mana cost the back face does not have
//! (CR 118.6, 118.9a). What the spell's own text says of a graveyard is a
//! replacement of that face, no part of the cast.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::Casting;
use gx_prog::spell::Timing;
use gx_state::event::emit::cast_as::TRANSFORMED;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::Program;

use super::super::Way;
use super::{Listing, printed_testable};
use crate::control::{Ctx, GameStore, StepError};

/// The face a card with disturb or More Than Meets the Eye is cast as (CR 712.8c, 702.162a).
pub(in crate::control::cast) const FACE: u8 = 1;

/// The disturb record of `card`, on its front face, while it is active.
pub(in crate::control::cast) fn record(prog: &dyn Program, card: u16) -> Option<&Casting> {
    chars::casting_active(prog, card, 0).find(|c| c.disturb())
}

/// The More Than Meets the Eye record of `card`, on its front face, while it is active (CR 702.162a).
pub(in crate::control::cast) fn converted_record(
    prog: &dyn Program,
    card: u16,
) -> Option<&Casting> {
    chars::casting_active(prog, card, 0).find(|c| c.more_than_meets_the_eye())
}

/// Whether `seat` may cast `(slot, card)` converted for its More Than Meets the Eye cost now
/// from any zone a permission allows (CR 702.162a, 601.3, 601.2g).
pub(in crate::control::cast) fn converted_castable_in_zone<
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
    (command, flash): (bool, bool),
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(rec) = converted_record(prog, card) else {
        return Ok(false);
    };
    let Some(mut spell) = prog.spell(card, FACE).map(|s| rec.price(s)) else {
        return Ok(false);
    };
    if command {
        spell.cost = super::super::total::with_generic(
            spell.cost,
            crate::control::commander::tax(cx.g, slot),
        );
    }
    if flash {
        spell.timing = Timing::Instant;
    }
    // CR 118.9d, 601.2f: the mana that a permission asks for beside is in the total of this cost too.
    spell = super::super::required_cost::with_pips(&spell, &memo.more);
    memo.way = Some(Way::Yard(FACE, TRANSFORMED));
    let ok = printed_testable(cx, seat, (slot, card), &spell, memo, false, FACE);
    memo.way = None;
    ok
}

/// Whether `seat` may cast `(slot, card)` from its hand or command zone converted for its
/// More Than Meets the Eye cost now (CR 702.162a, 601.3, 601.2g).
pub(in crate::control::cast) fn converted_castable<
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
    in_hand: bool,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let command = !in_hand && crate::control::commander::from_command(cx.g, seat, slot);
    if !in_hand && !command {
        return Ok(false);
    }
    converted_castable_in_zone(cx, seat, (slot, card), (command, false), memo)
}

/// Whether `seat` may cast the graveyard card `(slot, card)` for its disturb
/// cost now (CR 702.146a, 601.3, 601.2g).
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
    let Some(rec) = record(prog, card) else {
        return Ok(false);
    };
    // Engine point (wrong): the card is tested as its front face.
    let face = if gx_state::mutant::on("disturb-tests-front-face") {
        0
    } else {
        FACE
    };
    let Some(spell) = prog.spell(card, face).map(|s| rec.price(s)) else {
        return Ok(false);
    };
    memo.way = Some(Way::Yard(FACE, TRANSFORMED));
    let ok = printed_testable(cx, seat, (slot, card), &spell, memo, false, face);
    memo.way = None;
    ok
}
