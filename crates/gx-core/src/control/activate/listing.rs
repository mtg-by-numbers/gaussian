//! `gx-core::control::activate::listing`: priority and cost-payment
//! listings of activated abilities ([`list`], [`list_paying`], [`any_mana`]):
//! moved out of `activate.rs` unchanged, so that file keeps room under the
//! line cap.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::afford::Afford;
use super::bar::Bar;
use super::{ability_of, hand, operand, ready_in, walk};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, code};

/// Appends `seat`'s activations of class `cls` (`class::MANA` for mana
/// abilities, `class::ACTIVATE` for the rest; `paying` lists mana abilities
/// only, CR 605.3a) in slot, then index, order, decoding only the abilities
/// `act_sets::to_decode` names (B52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cls: u8,
    sink: &mut Sink,
) {
    // Abilities worked from a hand (CR 702.29): merged with the
    // battlefield's by slot, so the list stays in canonical order.
    if cls == crate::legal::class::ACTIVATE && cx.env.derive.prog.has_hand_abilities() {
        let mut held = crate::legal::Held::new();
        if hand::collect(cx, seat, &mut held) {
            list_except(cx, seat, (cls, false), Bar::NONE, Some(&mut held), sink);
            held.flush(u32::MAX, sink);
        } else {
            list_except(cx, seat, (cls, false), Bar::NONE, None, sink);
            hand::list(cx, seat, sink);
        }
        return;
    }
    list_except(cx, seat, (cls, false), Bar::NONE, None, sink);
}

/// [`list`] leaving out what `bar` bars.
fn list_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cls, paying): (u8, bool),
    bar: Bar,
    mut held: Option<&mut crate::legal::Held>,
    sink: &mut Sink,
) {
    let mana_class = cls == crate::legal::class::MANA;
    let mut af = Afford::new();
    walk(cx, seat, mana_class, true, |cx, slot, mut want| {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(cls, operand(slot, 0)), sink)
        {
            return false;
        }
        if bar.reserved == Some(slot) {
            return true;
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if ab.mana == mana_class
                && !bar.bars(slot, &ab)
                && ready_in(cx, seat, slot, &ab, paying, &mut af)
                && !sink.push(code(cls, operand(slot, i)))
            {
                return false;
            }
        }
        true
    });
}

/// Appends the mana abilities `seat` may activate while paying (CR 601.2g,
/// 605.3a), as `class::MANA` codes.
pub fn list_paying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    list_paying_bar(cx, seat, Bar::NONE, sink);
}

/// [`list_paying`] leaving out what `bar` bars.
pub fn list_paying_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    sink: &mut Sink,
) {
    list_except(cx, seat, (crate::legal::class::MANA, true), bar, None, sink);
}

/// Whether `seat` has a mana ability it may activate now.
pub fn any_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    any_mana_bar(cx, seat, Bar::NONE)
}

/// [`any_mana`] leaving out what `bar` bars.
pub fn any_mana_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
) -> bool {
    let mut s = Sink::nth(0);
    list_paying_bar(cx, seat, bar, &mut s);
    s.count() > 0
}
