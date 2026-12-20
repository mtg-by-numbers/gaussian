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
use gx_view::derive::{Buffer, ViewId};

use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid, emit};

/// Engine point (CR 107.6): wrong, `{Q}` asks for and pays nothing.
#[cold]
fn dropped() -> bool {
    gx_state::mutant::on("untap-cost-dropped")
}

/// Whether the permanent in `slot` can pay `{Q}` now: tapped (CR 602.2b) and,
/// as a creature, not summoning sick unless it has haste (CR 302.6, 702.10c).
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    if dropped() {
        return true;
    }
    let Some(st) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.status)
    else {
        return false;
    };
    if st & status::TAPPED == 0 {
        return false;
    }
    // CR 614.17b: an untap that can't happen is no cost to pay.
    if cx.pull(ViewId::Chars).is_ok()
        && super::tap::cant_event(cx, usize::from(slot), EventKind::Untap, Event::untap)
        && !gx_state::mutant::on("cant-untap-cost-payable")
    {
        return false;
    }
    if st & status::SICK == 0 {
        return true;
    }
    let v = cx.d.view();
    gx_view::chars::get(&v, usize::from(slot)).is_none_or(|e| {
        gx_view::chars::types(&e) & super::super::super::combat::ty::CREATURE == 0
            || gx_view::chars::has(&e, gx_view::chars::kw::HASTE)
    })
}

/// Untaps the source (CR 107.6), or removes one stun counter from it instead
/// (CR 122.1d, 118.11), and moves past the leg (`nx`). A source that cannot
/// pay, or an untap a replacement drops, fails the activation.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    nx: u8,
) -> Result<Paid, StepError> {
    if !payable(cx, src.slot) {
        return Ok(Paid::Fail);
    }
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    if dropped() {
        return Ok(Paid::On(Flow::Continue));
    }
    let ev = if gx_state::mutant::on("untap-cost-skips-stun") {
        Event::untap(0, src.to_u32())
    } else {
        let r = cx.g.regions();
        r.slots.get(usize::from(src.slot)).map_or_else(
            || Event::untap(0, src.to_u32()),
            |s| crate::stun::untap_or_unstun(src.slot, r.counter_spill, s),
        )
    };
    if !emit(cx, f, &ev)? {
        return Ok(Paid::Fail);
    }
    Ok(Paid::On(Flow::Continue))
}
