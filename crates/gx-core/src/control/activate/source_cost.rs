//! `gx-core::control::activate::source_cost`: an ability whose cost includes
//! its source's mana cost (leg `spell_legs::MANA_COST_OF_SOURCE`; CR 118.6,
//! 202.1, 602.2b), granted to the cards in a graveyard.
//!
//! The decode (`act_sets::with_source_cost`) adds the source's printed mana
//! cost to the ability's own; this module gives the engine's side of it: the
//! same sum for the `Activate` frame, which reads its ability by routine
//! ([`in_frame`]), the source's hybrid and Phyrexian symbols, announced as
//! the ability's own ([`flex`], CR 107.4e, 107.4f, 118.13), and the refusal of
//! a source with no mana cost ([`payable`], CR 118.6, the same rule a
//! flashback cost equal to the card's mana cost follows).
//!
//! The source's face is its own printed one ([`face`]): the leg is compiled
//! only on a granted graveyard row, and a card in a graveyard has no copy
//! value and shows its front face (CR 712.6a).
//!
//! Cost: one scan of the ability's legs; an ability without the leg reads
//! nothing more.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f).

use gx_prog::spell::{Ability, FlexPip};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::act_sets::{has_source_cost, with_source_cost};
use gx_view::derive::Program;

use super::super::{Ctx, FrameRef, GameStore};

/// The face whose mana cost the object in `slot` has: its own printed face,
/// `None` face down (CR 708.2: no mana cost).
fn face<G: GameStore>(g: &mut G, prog: &dyn Program, slot: u16) -> Option<(u16, u8)> {
    let s = g.regions().slots.get(usize::from(slot)).copied()?;
    gx_view::chars::ability_face(prog, false, &s, &[], usize::from(slot))
}

/// The slot of the source of the `Activate` frame `f`.
fn frame_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u16 {
    ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32).slot
}

/// `ab`, the ability of the `Activate` frame `f`, with its source's mana cost
/// added when its cost includes it (CR 602.2b, 601.2f): the frame's total is
/// the cost the listing offered.
pub(super) fn in_frame<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    ab: Ability<'p>,
) -> Ability<'p> {
    if !has_source_cost(&ab) {
        return ab;
    }
    let prog = cx.env.derive.prog;
    let slot = frame_slot(cx, f);
    with_source_cost(prog, face(cx.g, prog, slot), ab)
}

/// The hybrid and Phyrexian symbols of the mana cost of the source in `slot`
/// when `ab`'s cost includes it (CR 107.4e, 107.4f), else none.
pub(super) fn flex<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> &'p [FlexPip] {
    let prog = cx.env.derive.prog;
    // Engine point (CR 107.4e): the source's hybrid and Phyrexian symbols are not read.
    if !prog.has_flex_pips()
        || !has_source_cost(ab)
        || gx_state::mutant::on("source-cost-flex-unread")
    {
        return &[];
    }
    face(cx.g, prog, slot).map_or(&[], |(card, f)| prog.flex_pips(card, f))
}

/// [`flex`] for the source of the `Activate` frame `f`.
pub(super) fn flex_in_frame<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> &'p [FlexPip] {
    if !has_source_cost(ab) {
        return &[];
    }
    let slot = frame_slot(cx, f);
    flex(cx, slot, ab)
}

/// Whether the source in `slot` can pay `ab`'s cost as far as its mana cost
/// goes: an object with no mana cost cannot pay a cost that is its mana cost,
/// and no increase makes it payable (CR 118.6, 118.6a). True for an ability
/// without the leg.
pub(super) fn payable<G: GameStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    !has_source_cost(ab) || face(g, prog, slot).is_some_and(|(card, f)| !prog.face(card, f).no_cost)
}
