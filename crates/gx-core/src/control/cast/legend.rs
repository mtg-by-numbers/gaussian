//! `gx-core::control::cast::legend`: legendary instant and sorcery casting
//! restriction (CR 205.4e).
//!
//! A player cannot cast a legendary instant or sorcery spell unless that player
//! controls a phased-in legendary creature or legendary planeswalker
//! (CR 205.4e, 702.26b). Shared by the priority listing (`castable_card`),
//! flashback listing (`origin`), resolution casts (`resolving`), and the
//! 601.2e legality check (`stage::CHECK`).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars;

use crate::control::{Ctx, GameStore};

/// Card types gated by CR 205.4e (legendary instants and sorceries).
const LEGENDARY_SPELL: u16 =
    gx_prog::subtype_kinds::ty::INSTANT | gx_prog::subtype_kinds::ty::SORCERY;

/// Permanent card types that satisfy CR 205.4e (legendary creature or planeswalker).
const LEGENDARY_HOLDER: u16 =
    gx_prog::subtype_kinds::ty::CREATURE | gx_prog::subtype_kinds::ty::PLANESWALKER;

/// Whether `seat` satisfies CR 205.4e for a spell of printed card types
/// `types` and supertypes `supertypes`.
#[inline(always)]
pub(super) fn legendary_allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    types: u16,
    supertypes: u8,
) -> bool {
    if supertypes & gx_view::sba_cand::ty::LEGENDARY != 0 && types & LEGENDARY_SPELL != 0 {
        return controls_legend(cx, seat);
    }
    true
}

/// Whether the spell on the stack in `slot` satisfies CR 205.4e for `seat` at
/// the 601.2e legality check (`stage::CHECK`). Face-down spells (CR 708.4)
/// have no supertypes; transformed casts (`cast_as::TRANSFORMED`) use face 1.
#[inline(always)]
pub(super) fn slot_allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    seat: u8,
) -> bool {
    use gx_state::event::emit::cast_as;
    let Some((card, face, mode)) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| (s.card, s.face, s.cast_as))
    else {
        return true;
    };
    if mode == cast_as::FACE_DOWN {
        return true;
    }
    let face = if mode == cast_as::TRANSFORMED {
        1
    } else {
        face
    };
    let printed = cx.env.derive.prog.face(card, face);
    legendary_allowed(cx, seat, printed.types, printed.supertypes)
}

#[cold]
#[inline(never)]
fn controls_legend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    use gx_view::derive::{Buffer, ViewId};
    if cx.pull(ViewId::Chars).is_err() {
        return false;
    }
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    for &si in zone::segment(r.order, r.zones, r.index, bf) {
        let Some(s) = r.slots.get(usize::from(si)) else {
            continue;
        };
        if s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, usize::from(si)) else {
            continue;
        };
        if e.controller() == seat
            && gx_view::sba_cand::supertypes(&e) & gx_view::sba_cand::ty::LEGENDARY != 0
            && chars::types(&e) & LEGENDARY_HOLDER != 0
        {
            return true;
        }
    }
    false
}
