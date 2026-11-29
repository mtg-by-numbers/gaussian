//! `gx-core::control::land`: playing a land, a special action (CR 116.2a,
//! 305.1 to 305.3).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (the `SPECIAL` class, the priority handler's `SpecialAction` arm);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! - **Listing.** At a `Priority` decision the holder may play a land when
//!   it is the active seat, the stack is empty, the step is a main phase
//!   (305.1, 116.2a) and its lands played this turn (the seat record's
//!   `lands_played`, 01) are below [`limit`] (305.2). Only the holder's
//!   hand is walked, in ascending slot order; each land card gives
//!   `code(SPECIAL, slot)` (action [`action::PLAY_LAND`] in operand bits 16
//!   to 23). A card in hand is read by its printed face (no effect changes a
//!   hand card's types yet).
//! - **Action.** The land moves to the battlefield by a `ZoneMove` with
//!   cause `Play` through `act` (D4: enters-the-battlefield replacements and
//!   triggers see it; it never uses the stack, 305.1, 116.3). The fold counts
//!   it in `lands_played`. The player keeps priority with the pass count at
//!   zero, and CR 117.5's loop runs again before the next decision.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Seat;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, FrameRef, GameStore, StepError, priority, step};
use crate::legal::{Sink, class, code};

/// Special actions (the `SPECIAL` operand's bits 16 to 23; CR 116.2).
pub mod action {
    /// Play a land (CR 116.2a, 305.1).
    pub const PLAY_LAND: u32 = 0;
}

/// The land card type bit (02-signature order).
const LAND: u16 = 1 << 8;

/// Lands a seat may play this turn (CR 305.2). The one place the limit is
/// read: a format or an effect that raises it (305.2a, 305.2b) changes
/// this function only.
pub fn limit<G: EmitStore>(_g: &mut G, _seat: u8) -> u8 {
    1
}

/// `seat`'s lands played this turn (the seat record's `lands_played`).
pub fn played<G: EmitStore>(g: &mut G, seat: u8) -> u8 {
    g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s: &Seat| s.lands_played)
}

/// Whether `seat` may play a land now, cards aside (CR 305.1 to 305.3,
/// 116.2a): the active seat, a main phase, an empty stack, a land left.
fn may_play<G: EmitStore>(g: &mut G, seat: u8) -> bool {
    use core::mem::offset_of;
    use gx_state::store::d13_multiplayer::SeatHeader;
    let (active, cursor, stack) = {
        let r = g.regions();
        (
            r.seat_fields.get(offset_of!(SeatHeader, active)).copied(),
            r.turn_plan.cursor,
            zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len(),
        )
    };
    let main = cursor == step::id::MAIN1 || cursor == step::id::MAIN2;
    active == Some(seat) && main && stack == 0 && played(g, seat) < limit(g, seat)
}

/// Whether the card in `slot` is a land in `seat`'s hand.
fn land_in_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let prog = cx.env.derive.prog;
    cx.g.regions()
        .slots
        .get(usize::from(slot))
        .filter(|s| s.zone == zone::hand(usize::from(seat)))
        .is_some_and(|s| prog.face(s.card, s.face).types & LAND != 0)
}

/// Appends `seat`'s play-land actions, `code(SPECIAL, slot)` in ascending
/// slot order, to a priority decision's list. Walks the hand only.
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    if !may_play(cx.g, seat) {
        return;
    }
    let mut last: Option<u16> = None;
    loop {
        // The least land slot above the last one: ascending order without a
        // sort buffer; the hand is short and copies are rare enough.
        let next = {
            let prog = cx.env.derive.prog;
            let r = cx.g.regions();
            let slots = &*r.slots;
            zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)))
                .iter()
                .copied()
                .filter(|&s| last.is_none_or(|l| s > l))
                .filter(|&s| {
                    slots
                        .get(usize::from(s))
                        .is_some_and(|x| prog.face(x.card, x.face).types & LAND != 0)
                })
                .min()
        };
        let Some(slot) = next else {
            return;
        };
        last = Some(slot);
        if !sink.push(code(
            class::SPECIAL,
            u32::from(slot) | action::PLAY_LAND << 16,
        )) {
            return;
        }
    }
}

/// Plays the land in `slot` for `seat` (CR 305.1): checks the action is
/// still legal, then the `ZoneMove` (cause `Play`) through `act`. The seat
/// keeps priority with the pass count reset (116.3).
pub fn play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    arg: u32,
) -> Result<(), StepError> {
    let slot = (arg & 0xffff) as u16;
    if arg >> 16 != action::PLAY_LAND || !may_play(cx.g, seat) || !land_in_hand(cx, seat, slot) {
        return Err(StepError::OutOfRange);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    priority::after_action(cx, f)?;
    let to = pack_dest(zone::battlefield(cx.layout_seats()), Pos::Bottom);
    let ev = Event::zone_move(0, o.to_u32(), to, Cause::Play).with_seat(seat);
    // A replacement choice pushes its `Replace` frame above this one; the
    // `Priority` frame poses again once it pops.
    step::propose_one(cx, f.at, ev)?;
    Ok(())
}
