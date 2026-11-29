//! `gx-core::control::cast::faces`: choosing a face as a spell is cast (CR
//! 601.2a; 11 "Choosing a face"): either face of a modal double-faced card
//! (712.8b), one half of a split card (709.3), an Adventurer card as its
//! creature or as its Adventure (716.3), and an Adventurer card on an
//! adventure in exile as its creature only (716.3d).
//!
//! A cast action's operand is the slot (bits 0 to 15), the face (16 to 19)
//! and the cast-as mode (20 to 23); a normal card lists one action with
//! both 0, so its code is the same as before faces existed.
//!
//! Cost: one `Program::layout` read per card the listing already visits;
//! a normal card lists as before. Exile is read only when the seat's
//! `adventures` count, kept by the `ZoneMove` fold, is not 0.
//!
//! Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md).

use gx_prog::spell::Spell;
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::ce::part::layout;

use super::super::{Ctx, GameStore};
use super::{Listing, castable_card};
use crate::legal::{Sink, class, code};

/// A cast operand's slot, face and cast-as mode.
pub(super) const fn split(arg: u32) -> (u16, u8, u8) {
    (
        arg as u16,
        ((arg >> 16) & 0xf) as u8,
        ((arg >> 20) & 0xf) as u8,
    )
}

/// The cast operand of `slot` cast as `face` in mode `mode`.
pub(super) const fn arg(slot: u16, face: u8, mode: u8) -> u32 {
    slot as u32 | ((face & 0xf) as u32) << 16 | ((mode & 0xf) as u32) << 20
}

/// The spell of face `face` of the card in `slot`.
pub(super) fn spell_at<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
    face: u8,
) -> Option<Spell<'p>> {
    let card = g.regions().slots.get(usize::from(slot))?.card;
    prog.spell(card, face)
}

/// Whether `s` is a card on an adventure in exile that `seat` owns (CR
/// 716.3d; the permission is the owner's, see 11 "Built decisions").
pub(super) fn on_adventure(s: &Slot, seat: u8, n: usize) -> bool {
    s.zone == zone::exile(n) && s.cast_as == cast_as::ON_ADVENTURE && s.owner() == seat
}

/// The faces and modes a card of `lay` may be cast as from a hand (an
/// Adventurer on an adventure offers face 0 only): at most two, `None` past
/// the end.
fn options(lay: u8) -> [Option<(u8, u8)>; 2] {
    match lay {
        layout::MODAL => [Some((0, cast_as::NORMAL)), Some((1, cast_as::NORMAL))],
        layout::SPLIT => [Some((1, cast_as::HALF)), Some((2, cast_as::HALF))],
        layout::ADVENTURE => [Some((0, cast_as::NORMAL)), Some((1, cast_as::INSET))],
        _ => [Some((0, cast_as::NORMAL)), None],
    }
}

/// The card in `slot`: its id, whether `seat` may cast it from where it is
/// (its hand, or an adventure in exile, CR 716.3d), and whether it is on
/// an adventure; one slot read.
pub(super) fn read_card<G: EmitStore>(g: &mut G, seat: u8, slot: u16) -> (u16, bool, bool) {
    let r = g.regions();
    r.slots
        .get(usize::from(slot))
        .map_or((0, false, false), |s| {
            let away = on_adventure(s, seat, r.n);
            (
                s.card,
                s.zone == zone::hand(usize::from(seat)) || away,
                away,
            )
        })
}

/// Appends the cast actions of the card in `slot`, one per castable face;
/// false when the sink is full. The slot is read once; a normal card in a
/// hand lists one action exactly as before faces existed.
pub(super) fn list_card<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    sink: &mut Sink,
    memo: &mut Listing,
) -> bool {
    let (card, ok, away) = read_card(cx.g, seat, slot);
    let lay = cx.env.derive.prog.layout(card);
    if lay == layout::NORMAL || away {
        return !castable_card(cx, seat, slot, (card, ok), 0, memo).unwrap_or(false)
            || sink.push(code(class::CAST, u32::from(slot)));
    }
    for (face, mode) in options(lay).into_iter().flatten() {
        if castable_card(cx, seat, slot, (card, ok), face, memo).unwrap_or(false)
            && !sink.push(code(class::CAST, arg(slot, face, mode)))
        {
            return false;
        }
    }
    true
}

/// Appends `seat`'s cards on an adventure in exile (CR 716.3d), in slot
/// order, when its count says it has any.
pub(super) fn list_adventures<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    memo: &mut Listing,
) {
    let any =
        cx.g.regions()
            .seats
            .get(usize::from(seat))
            .is_some_and(|s| s.adventures > 0);
    if !any {
        return;
    }
    let mut last: Option<u16> = None;
    loop {
        let next = {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::exile(r.n))
                .iter()
                .copied()
                .filter(|&s| last.is_none_or(|l| s > l))
                .filter(|&s| {
                    r.slots
                        .get(usize::from(s))
                        .is_some_and(|x| on_adventure(x, seat, r.n))
                })
                .min()
        };
        let Some(slot) = next else {
            return;
        };
        last = Some(slot);
        if !list_card(cx, seat, slot, sink, memo) {
            return;
        }
    }
}
