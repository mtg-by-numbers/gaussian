//! `gx-core::control::choose::round`: an APNAP round's seats, its seat
//! advance and the one-batch hand discard (CR 101.4, 101.3, 701.9).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! A `Choose` frame with [`APNAP`](super::APNAP) set takes every live seat in
//! turn order from `start` ([`apnap_done`]); one op's each-opponent discard
//! leaves the discarding seat out ([`round_mask`]); a seat whose hand holds no
//! more cards than it owes discards them all with no choice posed
//! ([`take_all`], CR 101.3). [`hand_seat`] is the reverse read: whose hand a
//! zone is.
//!
//! Cost: one bit test per seat for the round mask; a hand scan only for an
//! each-player discard.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::Buffer;

use super::{
    APNAP, CKIND, Ctx, GameStore, PICKED, REG, SET, StepError, byte, discard, kind, open, slots,
};
use crate::control::combat::SlotSet;

/// The seats that choose in the frame at `at`: the live seats, less the
/// seat an each-opponent discard excludes (its `reg` is `2 + seat`; `reg` 1
/// is every player, 0 a single chooser).
pub(super) fn round_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u8 {
    let live = cx.live_mask();
    let (ck, reg) = (byte(cx.g, at + CKIND), byte(cx.g, at + REG));
    match reg.checked_sub(2) {
        Some(skip) if ck & APNAP != 0 && ck & 0x0f == kind::HAND && skip < 8 => {
            live & !(1u8 << skip)
        }
        _ => live,
    }
}

/// Picks every open candidate of `seat` at once when it holds no more than are
/// owed; returns the seat's pick count after. Only an each-player discard and
/// one with cards that can't be discarded ([`super::discard`]) ask this.
pub(super) fn take_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (seat, ck): (u8, u8),
    (picked, max): (u8, u8),
) -> Result<u8, StepError> {
    let allowed = discard::open_set(cx, at, seat);
    if allowed.is_none() && ck & APNAP == 0 {
        return Ok(picked);
    }
    let allowed = allowed.as_ref();
    let owed = usize::from(max.saturating_sub(picked));
    let mut held = 0;
    for i in 0..slots(cx.g) {
        held += usize::from(takes(cx, at, seat, i, allowed));
    }
    if held == 0 || held > owed {
        return Ok(picked);
    }
    for i in 0..slots(cx.g) {
        if takes(cx, at, seat, i, allowed) {
            let b = cx.read(at + SET + i / 8, 1) | 1 << (i % 8);
            cx.set(at + SET + i / 8, 1, b)?;
        }
    }
    cx.set(at + PICKED, 1, u64::from(max))?;
    Ok(max)
}

/// Whether the card in slot `i` is an open candidate of `seat` in [`take_all`].
#[inline(always)]
fn takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    seat: u8,
    i: usize,
    allowed: Option<&SlotSet>,
) -> bool {
    match allowed {
        Some(set) => discard::holds(set, i),
        None => open(cx.g, &cx.d.view(), at, kind::HAND, seat, i),
    }
}

/// Whether moving from `seat` to `next` passes the round's first seat. Every
/// seat is taken modulo `n`, so no operand under- or overflows (F8).
pub fn apnap_done(start: u8, seat: u8, next: u8, n: usize) -> bool {
    let n = n.max(1);
    let st = start as usize % n;
    let rel = |s: u8| (s as usize % n + n - st) % n;
    next == seat || rel(next) <= rel(seat)
}

/// The seat whose hand is zone `z`, if it is a hand of the game's seats.
pub(super) fn hand_seat(z: u8, n: usize) -> Option<u8> {
    let s = (z as usize).checked_sub(1)? / 3;
    (s < n && zone::hand(s) == z).then_some(s as u8)
}
