//! `gx-core::control::activate::costs::could`: "any type that a permanent
//! passing a filter could produce" (`spell_legs::COULD_PRODUCE`, CR 106.7,
//! 602.5b): an activation instruction, never paid, that keeps the ability
//! from being begun while no permanent passing the leg's filter has a mana
//! ability that could add mana of the leg's type.
//!
//! Costs, timing and the permanent's tapped state are ignored (CR 106.7), so
//! the read is the constant `ADD_MANA` words of each mana ability of the
//! permanent (a granted or intrinsic basic-land ability included, a chosen
//! colour resolved as the potential resolves it), an identity-limited ability
//! only for a controller whose commander identity has its colour (CR 903.4).
//! A permanent whose own ability carries this leg is followed: its filter is
//! read for that permanent's controller, and a permanent already entered is
//! skipped, so two such lands facing each other, or a land naming itself, add
//! nothing (CR 106.7).
//!
//! Cost: an ability with no such leg never enters this module; one that has
//! it walks the battlefield once per leg.

use gx_prog::spell::Leg;
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, GameStore};
use super::super::SLOT_WORDS;
use super::super::{identity, plain, potential, walk};

/// Whether `seat`, activating the ability of the permanent in `slot`, finds a
/// permanent passing `l.filter` that could make mana of type `l.n`.
#[inline(never)]
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() || cx.pull(ViewId::SbaCand).is_err() {
        return false;
    }
    // The source is entered first: its own ability adds nothing to itself.
    let mut seen: SlotSet = [0u32; SLOT_WORDS];
    mark(&mut seen, slot);
    any(cx, seat, slot, l, &mut seen)
}

fn mark(seen: &mut SlotSet, slot: u16) {
    if let Some(w) = seen.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

fn marked(seen: &SlotSet, slot: u16) -> bool {
    seen.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}

/// Whether some permanent passing `l.filter` for `seat` (the source in `slot`
/// being the ability's) that is not in `seen` could make type `l.n`.
fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
    seen: &mut SlotSet,
) -> bool {
    let set = super::fit_set(cx, l, (seat, slot, false, None, None));
    members(&set, 0).any(|si| {
        let si = si as u16;
        if marked(seen, si) {
            return false;
        }
        mark(seen, si);
        could_make(cx, si, l.n, seen)
    })
}

/// Whether the permanent in `si` has a mana ability that could add type `ty`.
fn could_make<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: u16,
    ty: u16,
    seen: &mut SlotSet,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some(slot) = cx.g.regions().slots.get(usize::from(si)).copied() else {
        return false;
    };
    let (at, ctrl, mut want) = {
        let v = cx.d.view();
        let at = chars::ability_face(prog, chars::copies(v.ce_orders), &slot, v.chars, si.into());
        let ctrl = chars::get(&v, usize::from(si)).map_or(0, |e| e.controller());
        // The tapped state is ignored: every `{T}` ability stays in the mask.
        let m = act_sets::to_decode(&v, usize::from(si), true, false);
        (at, ctrl, u64::from(m))
    };
    if want == u64::from(act_sets::OVERFLOW) {
        want = walk::decode_overflow_slot(cx, si, true, false);
    }
    let chosen = potential::chosen_ty(cx, si);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, si, i) else {
            break;
        };
        if !ab.mana || !identity::identity_ok(cx.g, ctrl, ab.identity) {
            continue;
        }
        let adds = ab.effect.ops.iter().any(|&op| {
            potential::yield_chosen(op, ab.effect.consts, (chosen, false)).is_some_and(|w| {
                let key = unit::key_of(w);
                u16::from(unit::ty(key)) == ty && (w >> 16) & 0xff != 0
            })
        });
        if !adds {
            continue;
        }
        // CR 106.7: an ability that is itself a "could produce" is as good as
        // what it could produce, for its own controller.
        let nested = ab
            .costs
            .iter()
            .find(|x| x.kind == spell_legs::COULD_PRODUCE);
        if nested.is_none_or(|n| any(cx, ctrl, si, n, seen)) {
            return true;
        }
    }
    false
}
