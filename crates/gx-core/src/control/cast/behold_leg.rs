//! `gx-core::control::cast::behold_leg`: paying reveal-based legs of a cast's
//! cost — behold (CR 701.4a, 701.20a) and reveal your hand (CR 118.3, 118.9,
//! 601.2b, 701.16a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, step};
use super::CURSOR;

/// Whether `kind` is a cast cost leg paid automatically without an object choice.
pub(super) const fn auto_leg(kind: u8) -> bool {
    matches!(kind, leg::LIFE | spell_legs::REVEAL_HAND)
}

/// CR 118.3, 118.9, 601.2b, 701.16a: reveals every card in `seat`'s hand to
/// every player in one batch; an empty hand pays it with nothing emitted.
pub(super) fn reveal_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    next: u16,
) -> Result<Flow, StepError> {
    let (n_seats, count) = {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        (r.n, hand.len())
    };
    let all = (1u32 << n_seats) - 1;
    for i in 0..count {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        let Some(&slot) = hand.get(i) else { break };
        let incarnation = r.slots.get(usize::from(slot)).map_or(0, |s| s.incarnation);
        let obj = ObjRef { slot, incarnation };
        step::stage(
            cx,
            i,
            Event::new(gx_state::event::EventKind::Reveal, 0)
                .with_a(obj.to_u32())
                .with_b(all),
        )?;
    }
    cx.set_pc(f.at, next)?;
    let _ = step::propose(cx, f.at, count)?;
    Ok(Flow::Continue)
}

/// CR 701.4a, 701.20a: a beheld card in hand is revealed to every player; a
/// beheld permanent is only chosen. Either way the pick counts.
pub(super) fn behold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    obj: ObjRef,
) -> Result<(), StepError> {
    let n = cx.g.regions().n;
    let on_bf =
        cx.g.regions()
            .slots
            .get(usize::from(obj.slot))
            .is_some_and(|s| s.zone == zone::battlefield(n));
    if !on_bf {
        let ev = [Event::new(gx_state::event::EventKind::Reveal, 0)
            .with_a(obj.to_u32())
            .with_b((1u32 << n) - 1)];
        let env = &mut *cx.env;
        crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
            .map_err(|e| super::super::replace::step_error(e, f))?;
    }
    let picked = cx.read(f.at as usize + CURSOR, 1);
    cx.set(f.at as usize + CURSOR, 1, picked.saturating_add(1))
}
