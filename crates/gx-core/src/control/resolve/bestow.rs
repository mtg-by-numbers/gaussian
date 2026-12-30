//! `gx-core::control::resolve::bestow`: Aura spells as they resolve: the
//! `Attach` an entering Aura spell carries (CR 608.3c), and a bestowed Aura
//! spell whose target is illegal as it begins resolving (CR 702.103e).
//!
//! A spell cast bestowed shows face 1 of its card (`layout::BESTOW`, the
//! bestowed Aura, 702.103b). As it begins resolving with its one target
//! illegal, it ceases to be bestowed (`SetFace` `BESTOW_END`: face 0 is up)
//! and continues resolving as a creature spell (608.3b does not remove it):
//! the caller then puts it onto the battlefield as a permanent spell. A mutating
//! creature spell does the same (CR 702.140b). Cost:
//! one slot read and one layout read, only for a spell with no legal target.
//!
//! Design: [702-b-faces.md](../../../../../docs/rules/702-b-faces.md).

use gx_state::event::emit::face_change;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce::part::layout;

use super::{Ctx, GameStore, StepError};

/// Whether the spell `o` in slot `si` was a bestowed Aura spell or a mutating creature
/// spell, which now ceased to be one (CR 702.103e, 702.140b): its `SetFace` is emitted.
pub(super) fn ended<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    si: Option<usize>,
) -> Result<bool, StepError> {
    let bestowed = si
        .and_then(|si| cx.g.regions().slots.get(si).map(|s| (s.card, s.face)))
        .is_some_and(|(card, face)| face == 1 && layout::own_cost(cx.env.derive.prog.layout(card)));
    // The wrong engine (scoped point `BestowIllegalTargetRemoved`) removes it
    // as an Aura spell with no legal target (608.3b).
    // So does `mutate-illegal-target-removed` a mutating one (CR 702.140b).
    let removed = || {
        gx_state::mutant::on("bestow-illegal-target-removed")
            || gx_state::mutant::on("mutate-illegal-target-removed")
    };
    if !bestowed || removed() {
        return Ok(false);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::SetFace, b)
        .with_a(o.to_u32())
        .with_cause(face_change::BESTOW_END);
    cx.emit_with(&ev, &[])?;
    Ok(true)
}

/// CR 608.3c, 603.6a: an Aura spell becomes attached to its target as it
/// enters, so `Attach` rides in the entering `ZoneMove`'s batch, right
/// after it, naming the object the move makes (the slot's next
/// incarnation, 400.7). Triggers collected after the batch see it attached,
/// and a batch that waits on a replacement choice keeps the `Attach` with
/// it. A move a replacement sent elsewhere drops
/// the row (`replace`: the Aura attaches to nothing).
pub(super) fn entering_attach(o: ObjRef, host: u32) -> Event {
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    Event::new(K::Attach, 0).with_a(me.to_u32()).with_b(host)
}
