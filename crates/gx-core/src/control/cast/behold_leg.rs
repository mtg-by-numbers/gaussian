//! `gx-core::control::cast::behold_leg`: paying reveal-based legs of a cast's
//! cost — behold (CR 701.4a, 701.20a) and reveal your hand (CR 118.3, 118.9,
//! 601.2b, 701.16a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::activate::costs::event;
use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, step};
use super::CURSOR;

/// CR 118.3, 118.9, 601.2b, 701.16a: reveals every card in `seat`'s hand to
/// every player in one batch; an empty hand pays it with nothing emitted.
pub(super) fn reveal_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    next: u16,
) -> Result<Flow, StepError> {
    let r = cx.g.regions();
    let count = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))).len();
    let (mut staged, by) = (0, super::several::by(super::obj(cx, f), seat));
    for i in 0..count {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(&slot) = hand.get(i) else { break };
        if r.slots
            .get(usize::from(slot))
            .is_some_and(|s| zone::no_card(s, r.n))
        {
            continue;
        }
        let part = (spell_legs::REVEAL_HAND, 1);
        staged = event::stage(cx, staged, part, usize::from(slot), by)?;
    }
    cx.set_pc(f.at, next)?;
    let _ = step::propose(cx, f.at, staged)?;
    Ok(Flow::Continue)
}

/// CR 701.4a, 701.20a: a beheld card in hand is revealed to every player (`ev`); a
/// beheld permanent is only chosen. Either way the pick counts.
pub(super) fn behold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: Option<Event>,
) -> Result<(), StepError> {
    if let Some(ev) = ev {
        let env = &mut *cx.env;
        crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &[ev], &[], &[])
            .map_err(|e| super::super::replace::step_error(e, f))?;
    }
    let picked = cx.read(f.at as usize + CURSOR, 1);
    cx.set(f.at as usize + CURSOR, 1, picked.saturating_add(1))
}
