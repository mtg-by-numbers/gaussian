//! `gx-core::control::cast::origin::aftermath`: the aftermath half of a split
//! card, cast only from its owner's graveyard (CR 702.127a).
//!
//! Aftermath is three statics: the half may be cast from its owner's graveyard,
//! it may not be cast from any other zone (the hand offers the first half only,
//! [`super::super::faces::options`]) and a spell cast from a graveyard this way
//! is exiled instead of going anywhere else when it leaves the stack
//! ([`super::leave_to_slot`]). The half is cast for its own mana cost, not an
//! alternative one (CR 118.9 does not apply), so its tests are the printed
//! cast's with the half's face ([`super::printed_testable`]): its own timing
//! (CR 117.1a), targets and cost.
//!
//! Cost: one `Program::split_flags` read per graveyard card of a split layout,
//! and only when some card has an aftermath half (`Program::has_aftermath`).
//!
//! Design: `design-layouts-adventure-split` sections 7 and 8.4.

use gx_view::ce::part::{layout, split};
use gx_view::derive::Program;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::Way;
use super::{AFTERMATH, FLASHBACK, Listing, given, operand, printed_testable};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// Whether `card` is a split card whose second half has aftermath.
pub(in crate::control) fn has(prog: &dyn Program, card: u16) -> bool {
    prog.has_aftermath()
        && prog.layout(card) == layout::SPLIT
        && prog.split_flags(card) & split::AFTERMATH != 0
}

/// Whether a spell cast as `cast_as` is exiled as it leaves the stack: one
/// cast with flashback (CR 702.34a) or as an aftermath half (CR 702.127a).
/// The wrong engines (points `flashback-stays-in-graveyard` and
/// `aftermath-to-graveyard`) send such a spell to the graveyard.
pub(super) fn exiled_cast(cast_as: u8) -> bool {
    (matches!(cast_as, FLASHBACK | given::CAST_AS)
        && !gx_state::mutant::on("flashback-stays-in-graveyard"))
        || (cast_as == AFTERMATH && !gx_state::mutant::on("aftermath-to-graveyard"))
}

/// Whether `seat` may cast the aftermath half of the graveyard card
/// `(slot, card)` now.
fn castable<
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
    let Some(spell) = cx.env.derive.prog.spell(card, 2) else {
        return Ok(false);
    };
    memo.way = Some(Way::Yard(2, AFTERMATH));
    let ok = printed_testable(cx, seat, (slot, card), &spell, memo, true, 2);
    memo.way = None;
    ok
}

/// Pushes the aftermath cast of `(slot, card)` when it is castable now;
/// `false` when the sink is full.
pub(super) fn push<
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
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    !castable(cx, seat, (slot, card), memo).unwrap_or(false)
        || sink.push(code(class::CAST, operand(slot, 2, AFTERMATH)))
}
