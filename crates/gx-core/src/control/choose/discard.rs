//! `gx-core::control::choose::discard`: the cards a discard may take from a hand (CR 701.9b, 514.1, 101.4)
//! while an effect says that some card can't be discarded (CR 101.3, 608.2d, 614.17b).
//!
//! A `HAND` choice keeps no candidates in its frame: it offers the hand as it stands. So the test runs each time the
//! choice is posed, listed or answered, on the chooser's own hand, and the frame, which every player's view of the
//! game carries, says nothing about which card is left out.
//!
//! Cost: one compare for a choice of another kind; for a `HAND` choice one load more in a program without a card that
//! forbids a move (`Program::has_cant_move`).

use gx_prog::spell::leg;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::Buffer;

use super::{
    CKIND, Ctx, DEST, FrameKind, GameStore, MIN, OBJECT_BASE, PICKED, SEAT, Sink, StepError,
    any_left, byte, class, code, kind, open_one, picked_slot, pull_chars,
};
use crate::control::activate::{SLOT_WORDS, costs};
use crate::control::combat::{SlotSet, members};

/// The cards that `seat` may still pick in the `HAND` choice at `at`; `None` when no effect forbids a discard, or the
/// choice is no discard, and the whole hand is offered. Expects `Chars` pulled.
#[inline]
pub(super) fn open_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    seat: u8,
) -> Option<SlotSet> {
    if byte(cx.g, at + CKIND) & 0x0f != kind::HAND || !cx.env.derive.prog.has_cant_move() {
        return None;
    }
    allowed(cx, at, seat)
}

/// [`open_set`] in a game with a card that forbids a move.
#[cold]
#[inline(never)]
fn allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    seat: u8,
) -> Option<SlotSet> {
    // Engine point (CR 608.2d): wrong, a card that can't be discarded is offered.
    if gx_state::mutant::on("discard-offers-a-forbidden-card") {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    // CR 103.5: a mulligan puts cards on the bottom of the library.
    let discards = matches!(cx.frame(dest)?.kind, FrameKind::Step | FrameKind::Resolve);
    if !discards || !costs::gives_watched(cx, leg::DISCARD) {
        return None;
    }
    let mut set = hand_allowed(cx, seat);
    for (w, bits) in set.iter_mut().enumerate() {
        for b in 0..32 {
            if *bits >> b & 1 != 0 && picked_slot(cx.g, at, w * 32 + b) {
                *bits &= !(1 << b);
            }
        }
    }
    Some(set)
}

/// The cards in the hand of `seat` that can be discarded.
fn hand_allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> SlotSet {
    let mut set: SlotSet = [0; SLOT_WORDS];
    for i in 0.. {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(si) = hand.get(i).map(|&s| usize::from(s)) else {
            break;
        };
        if r.slots.get(si).is_some_and(|s| zone::no_card(s, r.n)) {
            continue;
        }
        if !costs::cant_give(cx, (leg::DISCARD, 1), si, (seat, costs::Whose::Now))
            && let Some(w) = set.get_mut(si / 32)
        {
            *w |= 1 << (si % 32);
        }
    }
    set
}

/// Whether an effect says that no card in the hand of `seat` can be discarded, so that the cleanup discard is over
/// though the hand is over its size (CR 514.1, 101.3).
pub(in crate::control) fn none<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    if !cx.env.derive.prog.has_cant_move() {
        return Ok(false);
    }
    pull_chars(cx)?;
    Ok(costs::gives_watched(cx, leg::DISCARD) && hand_allowed(cx, seat).iter().all(|&w| w == 0))
}

/// Whether a card is left for `seat` to pick in the choice of kind `k` at `at`. Expects `Chars` pulled.
pub(super) fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    k: u8,
    seat: u8,
) -> bool {
    match open_set(cx, at, seat) {
        Some(set) => set.iter().any(|&w| w != 0),
        None => any_left(cx.g, &cx.d.view(), at, k, seat),
    }
}

/// Whether slot `i` is one that `seat` may pick in the choice of kind `k` at `at`. Expects `Chars` pulled.
pub(super) fn is_open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (k, seat): (u8, u8),
    i: usize,
) -> bool {
    match open_set(cx, at, seat) {
        Some(set) => holds(&set, i),
        None => open_one(cx.g, &cx.d.view(), at, k, seat, i),
    }
}

/// Lists the discard at `at` when an effect forbids one, and says whether it did. Expects `Chars` pulled.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    sink: &mut Sink<'_>,
) -> bool {
    let seat = byte(cx.g, at + SEAT);
    let Some(set) = open_set(cx, at, seat) else {
        return false;
    };
    for i in members(&set, 0) {
        if !sink.push(code(class::CHOOSE, OBJECT_BASE + i as u32)) {
            return true;
        }
    }
    if byte(cx.g, at + PICKED) >= byte(cx.g, at + MIN) {
        sink.push(code(class::DONE, 0));
    }
    true
}

/// Whether `set` holds slot `i`.
pub(super) fn holds(set: &SlotSet, i: usize) -> bool {
    set.get(i / 32).is_some_and(|w| w >> (i % 32) & 1 != 0)
}
