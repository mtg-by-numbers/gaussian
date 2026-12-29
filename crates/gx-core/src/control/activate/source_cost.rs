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
//! The source's face ([`face`]) is its own printed one in a graveyard, where a card has no copy value and
//! shows its front (CR 712.6a), and the copiable one on the battlefield, where "sacrifice this unless you
//! pay its mana cost" asks for it as something resolves ([`of`], CR 118.12).
//!
//! Cost: one scan of the ability's legs; an ability without the leg reads
//! nothing more.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#total-cost-6012f).

use gx_prog::spell::{Ability, FlexPip, Leg};
use gx_prog::spell_legs::{MANA_COST_OF_SOURCE, OF_ITS_CARD};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::act_sets::{has_source_cost, with_source_cost};
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, FrameRef, GameStore};

/// The face whose mana cost the object in `slot` has: of a permanent as `chars::devotion::cost_face` reads
/// its copiable values (CR 707.2), elsewhere the card's own printed face. `None` for an object with no mana
/// cost, a face-down one's too (CR 118.6, 202.1b, 708.2), unless `ab` turns it up for the cost printed on its card (CR
/// 701.40b, 701.58b).
fn face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Option<(u16, u8)> {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let si = usize::from(slot);
    let s = r.slots.get(si).copied()?;
    let printed = |l: &Leg| l.kind == MANA_COST_OF_SOURCE && l.n == OF_ITS_CARD;
    if ab.costs.iter().any(printed) {
        return Some((s.card, 0));
    }
    // Engine point (CR 707.2): wrong, a copy's mana cost is its own card's.
    if s.zone == zone::battlefield(r.n) && !gx_state::mutant::on("source-cost-of-a-copy-is-printed")
    {
        cx.pull(ViewId::Chars).ok()?;
        let e = gx_view::chars::get(&cx.d.view(), si)?;
        // Engine point (CR 719.3b, 707.9b): wrong, the cost is the one of the face whose abilities it has.
        if gx_state::mutant::on("source-cost-of-the-ability-face") {
            return super::plain::face_of(cx.g, &*cx.d, prog, slot);
        }
        return gx_view::chars::devotion::cost_face(prog, cx.g.regions().patches, e.copy);
    }
    gx_view::chars::ability_face(prog, false, &s, &[], si)
        .filter(|&(card, f)| !prog.face(card, f).no_cost)
}

/// `ab`, a cost paid as something of `src` resolves, with `src`'s mana cost added when it is part of it;
/// `None` when `src` has none or is no longer that object (CR 118.6, 400.7).
pub(super) fn of<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    src: ObjRef,
    ab: Ability<'p>,
) -> Option<Ability<'p>> {
    if !has_source_cost(&ab) {
        return Some(ab);
    }
    gx_state::store::resolve(cx.g.regions().slots, src)?;
    let prog = cx.env.derive.prog;
    let face = face(cx, src.slot, &ab)?;
    Some(with_source_cost(prog, Some(face), ab))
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
    let face = face(cx, slot, &ab);
    with_source_cost(prog, face, ab)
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
    face(cx, slot, ab).map_or(&[], |(card, f)| prog.flex_pips(card, f))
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
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    !has_source_cost(ab) || face(cx, slot, ab).is_some()
}
