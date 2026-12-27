//! `gx-core::control::cast::origin::faced`: the casts of a card whose layout is
//! not the plain one, from a zone where a permission lets it be cast.
//!
//! The face a card shows (face 0) is cast by every permission as a plain card's
//! is, so [`codes`] leaves it to `others`: a transforming card's front (CR
//! 712.8), a modal card's (712.8b), an Adventurer or Omen card itself (716.3),
//! a card with bestow or a prototype card cast the normal way (702.103a, 719.3).
//! What it adds, before those, are the other ways to cast the card:
//!
//! - under a permission to play the card (`exile_permit`), each further face a
//!   cast from the hand offers ([`faces::options`]) but a fused one, which only a
//!   hand allows (CR 702.102a): the other face of a modal card unless it is a
//!   land, either half of a split card (709.3) or of a Room, the Adventure or
//!   Omen, the card bestowed or prototyped. Their operand is the hand cast's, face
//!   and cast-as mode, since the spell is the same one;
//! - the aftermath half of a split card in a graveyard (702.127a);
//! - the copy of a prepared permanent's prepare spell (`prepared`).
//!
//! Not offered: a further face under a permission that changes what is paid (mana
//! of any type or colour, {2} instead of the mana cost), as the cast-as mode that
//! would say so is the face's own; the permission then lets the card be cast by
//! its face 0 only.
//!
//! Cost: one layout read a card a permission names; the rest is out of line and
//! runs for a card of another layout alone.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::layout;

use super::super::{Listing, UNCASTABLE, faces, operand};
use super::{aftermath, alt_cast, exile_permit, given, prepared, printed_testable};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};

/// Pushes the casts of `(slot, card)` that a card of another layout has beside
/// its face 0: `Some(false)` when the sink is full, `Some(true)` when the card is
/// done, `None` when `others` goes on to list its face 0. `recorded` is whether
/// the walk of the seat's own graveyard named it, `permitted` the walk of
/// `exile_permit`.
#[cold]
#[inline(never)]
pub(super) fn codes<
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
    (recorded, permitted): (bool, bool),
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> Option<bool> {
    let prog = cx.env.derive.prog;
    let lay = prog.layout(card);
    if permitted && lay == layout::PREPARE && prepared::offered(cx.g, seat, slot) {
        return Some(prepared::push(cx, seat, (slot, card), sink, memo));
    }
    // Engine point (CR 702.103a, 702.160a, 709.3, 716.3): a permission lists no
    // card of another layout.
    if gx_state::mutant::on("permits-list-plain-cards-only") {
        return Some(
            !(recorded && aftermath::has(prog, card))
                || aftermath::push(cx, seat, (slot, card), sink, memo),
        );
    }
    let named = permitted && (0..2).any(|f| exile_permit::names(cx, seat, (slot, f)));
    if named && !others(cx, seat, (slot, card), lay, sink, memo) {
        return Some(false);
    }
    if recorded && lay == layout::SPLIT && !given::push(cx, seat, (slot, card), sink, memo) {
        return Some(false);
    }
    let yard = recorded || (named && exile_permit::from_graveyard(cx.g, slot));
    if yard && aftermath::has(prog, card) {
        return Some(aftermath::push(cx, seat, (slot, card), sink, memo));
    }
    // CR 709.3: a split card is cast as a half, never as its face 0.
    matches!(lay, layout::SPLIT | layout::ROOM).then_some(true)
}

/// Pushes the casts of `(slot, card)` as each face a permission to play the card
/// adds to its face 0; `false` when the sink is full. Each is tested as the
/// printed cast is, at that face's own cost and timing (CR 601.3e, 709.3a,
/// 712.8c, 719.3).
fn others<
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
    lay: u8,
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    if exile_permit::held_any(cx, seat, slot).any() || exile_permit::held_two(cx, seat, slot) {
        return true;
    }
    let prog = cx.env.derive.prog;
    let flags = if lay == layout::SPLIT {
        prog.split_flags(card)
    } else {
        0
    };
    // An aftermath half is no option here: `codes` lists it, from a graveyard.
    for (face, mode) in faces::options(lay, flags, false).into_iter().flatten() {
        // Engine point (CR 702.102a): a permission offers the fused cast too.
        let fused = mode == cast_as::FUSED && !gx_state::mutant::on("permit-offers-fused");
        if (face, mode) == (0, cast_as::NORMAL) || fused {
            continue;
        }
        // CR 601.3e: the permission may cover some spells only.
        if !exile_permit::names(cx, seat, (slot, face)) {
            continue;
        }
        let printed = prog.face(card, face);
        // CR 118.6, 305.9: no mana cost to pay; a land face is played, not cast.
        if printed.no_cost || printed.types & UNCASTABLE != 0 {
            continue;
        }
        let Some(spell) = prog.spell(card, face) else {
            continue;
        };
        let castable = printed_testable(cx, seat, (slot, card), &spell, memo, true, face)
            .unwrap_or(false)
            || (prog.has_casting()
                && alt_cast::alt_castable(cx, seat, slot, (card, true), face, memo, false)
                    .unwrap_or(false));
        if castable && !sink.push(code(class::CAST, operand(slot, face, mode))) {
            return false;
        }
    }
    true
}
