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
use gx_prog::spell::Pips;
use gx_state::event::emit::cast_as::TRANSFORMED;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::Program;

use super::super::Way;
use super::{Listing, printed_testable};
use crate::control::{Ctx, GameStore, StepError};

/// The face a card with disturb is cast as from the graveyard (CR 712.8c).
pub(super) const FACE: u8 = 1;

/// The disturb record of `card`, on its front face, while it is active.
pub(in crate::control::cast) fn record(prog: &dyn Program, card: u16) -> Option<Casting> {
    chars::casting_active(prog, card, 0)
        .find(|c| c.disturb())
        .copied()
}

/// The mana a spell cast transformed costs: the disturb cost (CR 118.9), or
/// `None` for a card without disturb, which has no way to pay for that face.
#[cold]
#[inline(never)]
pub(super) fn cost(prog: &dyn Program, card: u16) -> Option<Pips> {
    record(prog, card).map(|c| c.pips)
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
    let Some(mut spell) = prog.spell(card, face) else {
        return Ok(false);
    };
    (spell.cost, spell.x) = (rec.pips, 0);
    memo.way = Some(Way::Yard(FACE, TRANSFORMED));
    let ok = printed_testable(cx, seat, (slot, card), &spell, memo, false, face);
    memo.way = None;
    ok
}
