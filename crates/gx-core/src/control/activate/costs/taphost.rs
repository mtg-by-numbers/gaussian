//! `gx-core::control::activate::costs::taphost`: "tap enchanted creature" as a
//! cost ([`gx_prog::spell_legs::TAP_HOST`], CR 602.2b, 701.26a, 303.4, 118.3),
//! and the test of "activate only if enchanted creature is untapped"
//! ([`gx_prog::spell::leg::HOST_UNTAPPED`], CR 602.5b).
//!
//! The host is the permanent the ability's source is attached to, read as it
//! resolves now (CR 400.7). The tap is no `{T}` of the host, so summoning
//! sickness does not stop it (CR 302.6); the host's controller need not be the
//! activator. It is payable only while the host is untapped, phased in and no
//! replacement stops the tap (CR 614.17b). No decision is posed.
//!
//! Cost: only an ability with the leg reaches this module; one slot read.

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::status;
use gx_view::derive::ViewId;

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid, emit};

/// The slot of the permanent the source in `slot` is attached to, if it
/// still resolves (CR 400.7).
pub(in crate::control::activate) fn host<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<u16> {
    let r = cx.g.regions();
    let at = r.slots.get(usize::from(slot))?.attached;
    store::resolve(r.slots, ObjRef::from_u32(at))
}

/// Whether the permanent in `h` is tapped. Engine point (CR 701.26a): the
/// tapped state is never read, by the activation test or by the tap cost.
fn tapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    h: u16,
) -> bool {
    !gx_state::mutant::on("host-untapped-ignored")
        && cx
            .g
            .regions()
            .slots
            .get(usize::from(h))
            .is_none_or(|s| s.status & status::TAPPED != 0)
}

/// Whether the host of the source in `slot` is untapped (CR 602.5): the test
/// "activate only if enchanted creature is untapped" makes.
pub(super) fn untapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    host(cx, slot).is_some_and(|h| !tapped(cx, h))
}

/// Whether the host of the source in `slot` can be tapped as a cost now
/// (CR 602.2b, 701.26a, 614.17b).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let Some(h) = host(cx, slot) else {
        return false;
    };
    let phased_out =
        cx.g.regions()
            .slots
            .get(usize::from(h))
            .is_none_or(|s| s.status & status::PHASED_OUT != 0);
    // CR 614.17b: a tap that can't happen is no cost to pay.
    !phased_out
        && !tapped(cx, h)
        && !(cx.pull(ViewId::Chars).is_ok() && super::tap::cant_tap(cx, usize::from(h)))
}

/// Taps the host (CR 701.26a) and moves past the leg (`nx`). A host that can
/// no longer pay, or a tap a replacement drops, fails the activation.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    nx: u8,
) -> Result<Paid, StepError> {
    if !payable(cx, src.slot) {
        return Ok(Paid::Fail);
    }
    let Some(h) = host(cx, src.slot) else {
        return Ok(Paid::Fail);
    };
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    // Engine point (CR 701.26a): the cost taps the source, not its host.
    let target = if gx_state::mutant::on("tap-host-cost-taps-source") {
        src.slot
    } else {
        h
    };
    let Some(inc) =
        cx.g.regions()
            .slots
            .get(usize::from(target))
            .map(|s| s.incarnation)
    else {
        return Ok(Paid::Fail);
    };
    let obj = ObjRef {
        slot: target,
        incarnation: inc,
    };
    if !emit(cx, f, &Event::tap(0, obj.to_u32()))? {
        return Ok(Paid::Fail);
    }
    Ok(Paid::On(Flow::Continue))
}
