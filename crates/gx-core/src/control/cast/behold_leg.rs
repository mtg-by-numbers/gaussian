//! `gx-core::control::cast::behold_leg`: paying a behold leg of a cast's cost
//! (CR 701.4a, 701.20a): a beheld card in hand is revealed, a beheld permanent
//! is only chosen; either way the pick counts.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::CURSOR;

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
