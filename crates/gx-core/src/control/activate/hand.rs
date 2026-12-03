//! `gx-core::control::activate` abilities worked from a hand (CR 702.29, 602.2, 113.6b).
//!
//! A card in a hand has no abilities of its own (CR 113.6b) except the ones
//! that say they work from there, and cycling does (CR 702.29a). The program
//! names them: `Program::hand_abilities(card, face)` is a bit per ability
//! index of the face (a card in a hand has its printed face: no copy, no
//! face-down state), and `Program::has_hand_abilities` is false for a
//! program with none, which is every listing's one bool.
//!
//! [`list`] appends, in slot then index order, each such ability of a card
//! in `seat`'s hand that is ready now (the listing's one [`Afford`]: the pool
//! or the seat's potential pays its mana, and its cost parts are payable,
//! `super::ready_in`). It runs only for `class::ACTIVATE` and has the
//! instant timing the ability gives (CR 602.2). The `Activate` frame then
//! runs as for a permanent: propose, total, the mana window, pay, the costs
//! (the discard of the source itself is a `leg::DISCARD` the frame pays at
//! its cost stage, posing one decision whose only option is the source), and
//! commit. A hand ability is never a mana ability (the compile refuses one).
//!
//! The cycled flag: an ability row's `zone` is `1` for a hand ability and has
//! bit `0x80` set for cycling (`gx_compile::cycling::{HAND, CYCLING}`), so a
//! frame's `Ability.zone & 0x80 != 0` says the discard it pays is a cycling
//! (CR 702.29c): the cost stage (`activate/costs.rs`) marks the discard it
//! emits with `gx_state::event::emit::CYCLED`.
//!
//! Cost: a program with none pays one bool. With some, one walk over the
//! seat's hand segment per priority listing (seven cards typically), one
//! mask read per card, and `ready_in` only for a card whose mask is set.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#activation-sets); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::ViewId;

use super::{Afford, operand, try_ready_in};

/// `Ability.zone` bit for cycling (`gx_compile::cycling::CYCLING`): the
/// discard the ability's cost pays is a cycling (CR 702.29c).
pub(super) const CYCLING: u8 = 1 << 7;

/// Whether `zone` is a player's hand (a zone code below the battlefield's
/// whose index is 1 mod 3, `gx_state::zone`).
pub(super) fn in_hand(zone: u8, bf: u8) -> bool {
    zone < bf && zone % 3 == 1
}
use crate::control::cast::SlotWalk;
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Held, Sink, class, code};

/// The printed card and face of the card in `slot` when it is in `seat`'s
/// hand and the program gives it hand abilities (a bit per index), else
/// `None`.
fn printed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Option<(u16, u8, u8)> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied()?;
    if s.zone != zone::hand(usize::from(seat)) {
        return None;
    }
    let mask = prog.hand_abilities(s.card, s.face);
    (mask != 0).then_some((s.card, s.face, mask))
}

/// Fills `held` with `seat`'s hand codes (the same as [`try_list`]); `Ok(false)`
/// when they do not fit, and nothing is held.
pub(super) fn try_collect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    held: &mut Held,
) -> Result<bool, StepError> {
    let mut err = None;
    let fit = held.fill(|s| {
        if let Err(e) = walk_hand(cx, seat, s) {
            err = Some(e);
        }
    });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(fit)
}

/// Appends `seat`'s activations from its hand, as `class::ACTIVATE` codes in
/// slot, then index, order (CR 602.2, 702.29a). A program with none costs
/// the one program read.
#[inline(always)]
pub(super) fn try_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if cx.env.derive.prog.has_hand_abilities() {
        walk_hand(cx, seat, sink)?;
    }
    Ok(())
}

/// [`try_list`] for a program that has hand abilities.
#[inline(never)]
fn walk_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let mut walk = SlotWalk::hand(cx.g, seat);
    let mut af = Afford::new();
    while let Some(slot) = walk.pop() {
        let Some((card, face, mut want)) = printed(cx, seat, slot) else {
            continue;
        };
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = prog.ability(card, face, i) else {
                break;
            };
            if ab.zone != 0
                && try_ready_in(cx, seat, slot, &ab, false, &mut af)?
                && !sink.push(code(class::ACTIVATE, operand(slot, i)))
            {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Whether `seat` may activate an ability of the card in `slot`, which is
/// in a hand: it is `seat`'s own hand (CR 113.6b: a card's abilities from a
/// hand are its controller's, and a card in a hand is its owner's) and the
/// program names a hand ability for the card. Which ability is the caller's
/// index; [`try_list`] offers only the named ones. `chars` is pulled.
pub(super) fn try_may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    if !cx.env.derive.prog.has_hand_abilities() {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    Ok(printed(cx, seat, slot).is_some())
}
