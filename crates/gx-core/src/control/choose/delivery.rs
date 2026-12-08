//! `gx-core::control::choose::delivery`: handing a finished `Choose` frame's picks over.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md). Split out of
//! `choose.rs` (a pure move, #2739).

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::{
    CKIND, DEST, Pick, REG, SET, START, answers, byte, has, kind, picked_slot, pull_chars, round,
    slots,
};
use super::{chosen, damage, flow, library, modal, name, object, option, pay, player, set};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, priority, step};
use gx_view::chars;
use gx_view::derive::Buffer;

/// Delivers every collected pick at once: object picks, in ascending slot
/// order, become the destination's rows in `env.staged` (returns how many,
/// for one `act` batch); yes or no answers go to the destination in APNAP
/// order from the first seat. A pick that no longer names a live seat's
/// object (its card ceased, left the hand or battlefield, or its seat
/// conceded after picking, CR 800.4a, 101.4) is skipped, never an error.
pub(super) fn deliver_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<usize, StepError> {
    let at = f.at as usize;
    let k = byte(cx.g, at + CKIND) & 0x0f;
    let dest = cx.read(at + DEST, 2) as u16;
    let reg = byte(cx.g, at + REG);
    let n = cx.seats();
    if k == kind::DAMAGE {
        return damage::deliver_amount(cx, f).map(|()| 0);
    }
    if k == kind::LIBRARY {
        return library::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::OBJECT {
        return object::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::SET {
        return set::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::NAME {
        return name::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::OPTION {
        return option::deliver_picks(cx, f).map(|()| 0);
    }
    if k == kind::PLAYER {
        return player::deliver_picks(cx, f).map(|()| 0);
    }
    if answers(k) {
        let (asked, yes) = (byte(cx.g, at + SET), byte(cx.g, at + SET + 1));
        let start = byte(cx.g, at + START);
        let live = round::round_mask(cx, at);
        for s in priority::apnap(start, asked, n) {
            if !has(live, s) {
                continue;
            }
            let pick = Pick::YesNo(has(yes, s));
            family!(k, m => m::deliver(cx, dest, s, reg, pick), deliver(cx, dest, s, reg, pick))?;
        }
        return Ok(0);
    }
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    let mut rows = 0;
    let live = round::round_mask(cx, at);
    pull_chars(cx)?;
    for i in 0..slots(cx.g) {
        if !picked_slot(cx.g, at, i) {
            continue;
        }
        let (o, seat) = {
            let v = cx.d.view();
            let r = cx.g.regions();
            let Some(s) = r.slots.get(i) else { continue };
            // A permanent's pick is its layer-2 controller's (D12, F7). A
            // pick whose card left its zone since (a seat that conceded:
            // CR 800.4a) has no seat and is dropped.
            let seat = match k {
                kind::HAND => round::hand_seat(s.zone, n),
                _ if s.zone == zone::battlefield(n) => chars::get(&v, i).map(|e| e.controller()),
                _ => None,
            };
            let o = ObjRef {
                slot: i as u16,
                incarnation: s.incarnation,
            };
            (o, seat)
        };
        let Some(seat) = seat.filter(|&s| has(live, s)) else {
            continue;
        };
        let row = family!(k, m => m::pick_row(kind, seat, o), pick_row(kind, seat, o))?;
        step::stage(cx, rows, row)?;
        rows += 1;
    }
    Ok(rows)
}

/// The row an object pick becomes at its destination: the `Step` frame's
/// cleanup discard, a `Resolve` frame's discard instruction (CR 701.9b: the
/// cards a player chose from their hand) or the `Game` frame's mulligan
/// bottoming; every other destination is `Unbuilt`.
fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    match dest {
        FrameKind::Step | FrameKind::Resolve => Ok(step::discard_row(seat, o)),
        FrameKind::Game => Ok(crate::control::game::bottom_row(seat, o)),
        other => Err(StepError::Unbuilt(other)),
    }
}

/// Hands a yes or no answer to the destination frame. No destination takes
/// one yet: every destination is `Unbuilt`.
pub fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    _seat: u8,
    _reg: u8,
    _pick: Pick,
) -> Result<(), StepError> {
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}
