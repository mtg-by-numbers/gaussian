//! `gx-core::control::game::order`: the order of a mulligan's bottomed cards.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//! Rules: [100 to 105](../../../../../docs/rules/100-105-general.md).
//!
//! A seat that keeps after its mulligans puts the cards it owes on the bottom
//! of its library in any order (CR 103.5). The `Choose` of the cards lands
//! them first; with two or more the seat then orders them as a scry orders an
//! end (`exec::library::scry`): one `LIBRARY` choice of one card per
//! position, from the top of the bottomed cards down, the last card being no
//! choice. The stage is the `Game` frame's pc
//! [`ORDER`](super::pc::ORDER) `| seat | left << 3`, `left` the cards not yet
//! placed: the bottom `left` cards of the seat's library. Each answer is one
//! `LibraryOrder` row (a reorder, no zone change) that puts the picked card
//! first among them, so the rest stay the bottom `left - 1`.
//!
//! The seat looked at the cards in its hand, so before the first pick it
//! knows them again (`LookAt`, as a scry's cards); no other seat does.
//!
//! Cost: at most six decisions, one `LibraryOrder` row each.

use gx_state::event::emit::library_order::order_head;
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::pc;
use crate::control::choose::{self, has, kind, picked_slot};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError};

/// The most cards a seat bottoms (CR 103.5: a hand of seven).
const MAX: usize = super::OPENING_HAND;

/// [`pc::ORDER`]: poses the next position's pick, or goes back to the
/// bottoms once at most one card is left (or the seat left, CR 800.4a).
/// The pc moves to the state after the pick before the choice is posed, so
/// a choice that delivers nothing still ends the stage.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    left: u8,
) -> Result<Flow, StepError> {
    let (cards, n) = bottom(cx, seat, left);
    // Engine point: the bottomed cards stay in pick order, none asked.
    let unordered = gx_state::mutant::on("mulligan-bottoms-unordered");
    if n < 2 || unordered || !has(cx.live_mask(), seat) {
        cx.set_pc(f.at, pc::BOTTOM)?;
        return Ok(Flow::Continue);
    }
    let cards = cards.get(..n).unwrap_or(&[]);
    look(cx, seat, cards)?;
    cx.set_pc(f.at, pc::ORDER | u16::from(seat) | (n as u16 - 1) << 3)?;
    let spec = choose::Spec {
        kind: kind::LIBRARY,
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    let at = choose::push(cx, &spec)?;
    choose::library::begin_slots(cx, at, cards)?;
    Ok(Flow::Continue)
}

/// The pick of the `Choose` frame at `at`, made by `seat`, for the `Game`
/// frame at `dest`: one `LibraryOrder` row that puts the picked card first
/// among the cards not yet placed (CR 103.5). A pick that is none of them
/// places nothing.
pub(crate) fn ordered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    at: usize,
) -> Result<(), StepError> {
    // The pc already holds the state after this pick (see [`run`]).
    let p = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.pc;
    if p == pc::OPENING {
        return super::opening::picked(cx, dest, seat, at);
    }
    let (cards, n) = bottom(cx, seat, (p >> 3 & 7) as u8 + 1);
    let cards = cards.get(..n).unwrap_or(&[]);
    let Some(pick) = cards
        .iter()
        .position(|&c| picked_slot(cx.g, at, usize::from(c)))
    else {
        return Ok(());
    };
    // The header, the picked card, then the others as they lie.
    let mut words = [0u16; MAX + 1];
    let rest = cards.iter().enumerate().filter(|&(i, _)| i != pick);
    let first = [
        order_head(n as u8, true),
        cards.get(pick).copied().unwrap_or(0),
    ];
    for (w, c) in words
        .iter_mut()
        .zip(first.into_iter().chain(rest.map(|(_, &c)| c)))
    {
        *w = c;
    }
    let b = cx.batch()?;
    let ev = Event::new(EventKind::LibraryOrder, b).with_seat(seat);
    emit::<J, L, G>(cx.g, cx.d, cx.log, &ev, words.get(..=n).unwrap_or(&[]))?;
    Ok(())
}

/// The bottom `left` cards of `seat`'s library (fewer when it holds fewer),
/// top first, and how many.
fn bottom<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    left: u8,
) -> ([u16; MAX], usize) {
    let mut out = [0u16; MAX];
    let r = cx.g.regions();
    let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
    let n = usize::from(left).min(MAX).min(lib.len());
    let tail = lib.get(lib.len() - n..).unwrap_or(&[]);
    for (o, &c) in out.iter_mut().zip(tail) {
        *o = c;
    }
    (out, n)
}

/// One `LookAt` row for `seat` per card it does not know (CR 103.5: they
/// came from its hand), in one batch.
fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cards: &[u16],
) -> Result<(), StepError> {
    let bit = 1u32 << seat;
    let mut b = None;
    for &c in cards {
        let Some(sl) = cx.g.regions().slots.get(usize::from(c)).copied() else {
            continue;
        };
        if u32::from(sl.known) & bit != 0 {
            continue;
        }
        let batch = match b {
            Some(x) => x,
            None => *b.insert(cx.batch()?),
        };
        let o = ObjRef {
            slot: c,
            incarnation: sl.incarnation,
        };
        cx.emit(
            &Event::new(EventKind::LookAt, batch)
                .with_a(o.to_u32())
                .with_b(bit),
        )?;
    }
    Ok(())
}
