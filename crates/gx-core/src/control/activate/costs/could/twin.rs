//! The walk `holds` made before the board existed: one walk of the battlefield
//! for each ask. Debug builds run it beside the board and require the same
//! answer, so the board cannot drift from the rule unseen.

use gx_prog::spell::Leg;
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::super::super::super::combat::{SlotSet, members};
use super::super::super::super::{Ctx, GameStore};
use super::super::super::{identity, plain, potential, walk};
use super::{mark, marked};

/// Whether some permanent passing `l.filter` for `seat` (the source in `slot`
/// being the ability's) that is not in `seen` could make type `l.n`.
pub(super) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
    seen: &mut SlotSet,
) -> bool {
    let set = super::super::fit_set(cx, l, (seat, slot, false, None, None));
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
