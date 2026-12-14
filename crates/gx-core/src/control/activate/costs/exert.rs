//! `gx-core::control::activate::costs::exert`: "exert this" as a cost
//! ([`gx_prog::spell_legs::EXERT_SELF`], CR 701.43a, 602.2b, 118.3).
//!
//! The source is marked exerted for the activator: its [`EXERT_LINK`] mask
//! gains the activator's seat bit, so it skips that seat's next untap step,
//! and an `Act(EXERTED)` row follows so "whenever you exert" triggers hear it
//! (CR 603.2). No decision is posed. A permanent already exerted for the seat
//! keeps its mark and exerts again at no further cost (CR 701.43b); the `Act`
//! row still follows, as the permanent was exerted again.
//!
//! Cost: only an ability with the leg reaches this module; one link scan.

use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::combat::require::EXERT_LINK;
use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{PART, Paid, emit};
use crate::marks::link_value;

/// Exerts `src` for `seat` (CR 701.43a) and moves past the leg (`nx`); a row
/// a replacement drops fails the activation.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    src: ObjRef,
    (seat, nx): (u8, u8),
) -> Result<Paid, StepError> {
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    let (obj, bit) = (src.to_u32(), 1u16 << seat);
    let prev = link_value(cx.g, obj, EXERT_LINK);
    // Engine point (CR 701.43a): wrong, the mark is never made.
    if prev & bit == 0 && !gx_state::mutant::on("exert-cost-leaves-no-mark") {
        let w = u32::from(EXERT_LINK) | (u32::from(prev | bit) << 16);
        if !emit(
            cx,
            f,
            &Event::new(EventKind::LinkSet, 0).with_a(obj).with_b(w),
        )? {
            return Ok(Paid::Fail);
        }
    }
    let act = Event::new(EventKind::Act, 0)
        .with_a(obj)
        .with_seat(seat)
        .with_cause(act_kind::EXERTED);
    if !emit(cx, f, &act)? {
        return Ok(Paid::Fail);
    }
    Ok(Paid::On(Flow::Continue))
}
