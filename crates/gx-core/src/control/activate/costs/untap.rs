//! `gx-core::control::activate::costs::untap`: `{Q}` as a cost
//! (`gx_prog::spell_legs::UNTAP_SELF`, CR 107.6, 602.2b, 118.3, 118.11, 122.1d,
//! 302.6).
//!
//! The leg untaps the ability's own source in the cost stage (or removes one
//! stun counter from it instead via `crate::stun::untap_or_unstun`, CR 122.1d,
//! 118.11), through `act` under the activation's undo mark, so untap
//! replacements and "becomes untapped" triggers see it. It is payable only
//! while the source is tapped (CR 602.2b), and a creature that is summoning
//! sick and has no haste cannot pay it (CR 302.6, as for `{T}`). No decision
//! is posed.
//!
//! Cost: only an ability with the leg reaches this module; it reads the
//! source's status and, when sick, its types once.

use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::derive::ViewId;

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::super::pay::settled;
use super::{PART, Paid, emit};

/// Engine point (CR 107.6): wrong, `{Q}` asks for and pays nothing.
#[cold]
fn dropped() -> bool {
    gx_state::mutant::on("untap-cost-dropped")
}

/// Whether an ability of the permanent in `slot` that asks for `{Q}` can be activated: tapped (CR 602.2b) and, as a
/// creature, not summoning sick ([`settled`]).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    if dropped() {
        return true;
    }
    let st = status_of(cx, slot);
    untaps(cx, slot) && st.is_some_and(|st| settled(cx, slot, st))
}

/// The status word of the permanent in `slot`.
fn status_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<u16> {
    (cx.g.regions().slots.get(usize::from(slot))).map(|s| s.status)
}

/// Whether the permanent in `slot` is tapped and can untap (CR 614.17b: an untap that can't happen is no cost to pay).
fn untaps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    status_of(cx, slot).is_some_and(|st| st & status::TAPPED != 0)
        && !(cx.pull(ViewId::Chars).is_ok()
            && super::tap::cant_event(cx, usize::from(slot), EventKind::Untap, Event::untap)
            && !gx_state::mutant::on("cant-untap-cost-payable"))
}

/// Untaps the source (CR 107.6), or removes one stun counter from it instead
/// (CR 122.1d, 118.11), and moves past the leg (`nx`). A source that is not tapped
/// any more, or an untap a replacement drops, fails the activation; whether it was summoning sick is asked as the
/// ability is activated, and not again (CR 302.6).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    nx: u8,
) -> Result<Paid, StepError> {
    if !dropped() && !untaps(cx, src.slot) {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    if dropped() {
        return Ok(Paid::On(Flow::Continue));
    }
    let ev = super::event::untapping(cx, src);
    if !emit(cx, f, &ev)? {
        return Ok(Paid::Fail);
    }
    Ok(Paid::On(Flow::Continue))
}
