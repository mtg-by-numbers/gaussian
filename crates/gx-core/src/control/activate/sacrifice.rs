//! `gx-core::control::activate::sacrifice`: the mana abilities that sacrifice
//! their own source, offered and chosen only while the total stays payable
//! (CR 601.2g, 601.2h, 605.3a, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The potential counts such a source as one unit, so a listing may say a
//! cast is payable only through it. Activating it is irreversible inside the
//! payment (the source is gone), so the window lists an ability of it, and
//! automatic payment picks one, only when the pool, what the ability adds
//! and the potential of every other source still pay the locked total. A
//! flexible source (one ability per colour) therefore offers the colours
//! that pay and no other, and a payment never ends in a dead window.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Afford, Bar, Ctx, GameStore, ability_of, operand, potential::free, potential::merge_all,
    potential_into_without, ready, ready_in, walk,
};
use crate::legal::{Sink, class, code};
use crate::mana::{self, Supply};

/// Whether activating `ab` (of the permanent in `slot`) leaves `total`
/// payable: the pool and its yield, plus every other source's potential.
/// An ability with no cost leg is always fine (a tap is not final). The
/// `reserved` source of an activation's own `{T}` is left out of the
/// potential with the sacrificed one, as the listing and the window's `stuck`
/// leave it out (CR 601.2h, 602.5a).
fn keeps_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    bar: &Bar,
    ab: &gx_prog::spell::Ability<'_>,
    total: &[u8; 8],
) -> bool {
    if ab.costs.is_empty() {
        return true;
    }
    let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
    potential_into_without(
        cx,
        seat,
        ([Some(slot), bar.reserved()], bar.lost.as_ref()),
        &mut s,
    );
    merge_all(&mut s.cells, ab);
    mana::pays(&s, total, 0)
}

/// [`super::list_paying_bar`] for a window whose locked total is
/// `total`: a sacrificing mana ability is listed only when it
/// [`keeps_payable`] (or the pool already pays).
pub fn list_paying_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    sink: &mut Sink,
) {
    let pooled = mana::plan(&mana::pool(cx.g, seat), total, 0).is_some();
    let mut af = Afford::new();
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return true;
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if ab.mana
                && !bar.bars(slot, &ab)
                && ready_in(cx, seat, slot, &ab, false, &mut af)
                && (pooled || keeps_payable(cx, seat, slot, &bar, &ab, total))
                && !sink.push(code(class::MANA, operand(slot, i)))
            {
                return false;
            }
        }
        true
    });
}

/// Automatic payment's last resort: the lowest slot and index of a
/// self-sacrificing mana ability that [`keeps_payable`], once the
/// mechanical sources cannot pay alone (a player keeps the artifact when
/// lands suffice).
pub fn first_sacrificing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
) -> Option<(u16, u8)> {
    let mut found = None;
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return true;
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if ab.mana
                && !ab.costs.is_empty()
                && free(&ab)
                && !bar.bars(slot, &ab)
                && ready(cx, seat, slot, &ab, true)
                && keeps_payable(cx, seat, slot, &bar, &ab, total)
            {
                found = Some((slot, i));
                return false;
            }
        }
        true
    });
    found
}
