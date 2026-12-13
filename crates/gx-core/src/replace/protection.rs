//! Protection's damage prevention (CR 702.16e) in phase 1 of the
//! replacement path (07 "Algorithms").
//!
//! Protection from a quality is a prevention effect that is always on: a
//! staged `DamageDealt` to a permanent whose `chars` entry has protection
//! from one of the source's colours is prevented before any index entry
//! is probed. It prevents all of it, so its order among the other
//! prevention and replacement effects (616.1) cannot change the result,
//! except against "can't be prevented" (CR 615.12), which it leaves whole.
//!
//! Cost: one `chars` read of the damaged permanent per `DamageDealt` row
//! probe (a byte compare: zero protection costs nothing more); the
//! source is read only when that byte is set. A game with no
//! protection reads one zero byte per damage row.

use gx_prog::filter::FilterCx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::View;

/// Whether protection prevents all of `ev` (CR 702.16e): a `DamageDealt`
/// to a live permanent protected from its source (a colour, a quality a
/// printed filter names, or everything: CR 702.16a, 702.16j), reading last
/// known information held by the resolving stack ability when the source has
/// left its zone (CR 113.7a, 608.2h).
pub(super) fn prevents<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    ev: &Event,
) -> bool {
    if ev.event_kind() != Some(K::DamageDealt) || ev.b < crate::exec::SEAT_LIMIT {
        return false;
    }
    // CR 615.12: damage that can't be prevented is not prevented by protection.
    if super::shield::unpreventable(Some(ev)) {
        return false;
    }
    let (to, src_slot) = {
        let slots = g.regions().slots;
        (
            store::resolve(slots, ObjRef::from_u32(ev.b)),
            store::resolve(slots, ObjRef::from_u32(ev.a)),
        )
    };
    let Some(to) = to else {
        return false;
    };
    // Engine point (CR 702.16e): wrong, damage a creature with protection
    // deals is prevented too.
    if gx_state::mutant::on("protection-prevents-its-own-damage")
        && src_slot
            .and_then(|s| chars::get(ch, usize::from(s)))
            .is_some_and(|e| chars::protection(&e) != 0)
    {
        return true;
    }
    let Some(prot) = chars::get(ch, usize::from(to)).filter(|e| chars::protection(e) != 0) else {
        return false;
    };
    let source = src_slot
        .and_then(|s| chars::get(ch, usize::from(s)))
        .or_else(|| {
            // CR 608.2h, 702.16e: a source that has left reads its last known
            // information, a departed target's row included (400.7).
            (ev.a != 0)
                .then(|| crate::act::held_lki(g, None, ev.a))
                .flatten()
        });
    let mut cx = FilterCx {
        controller: prot.controller(),
        source: ev.b,
        ..FilterCx::default()
    };
    // CR 607.2: a quality that asks for the protected permanent's own entry
    // choice reads it here, before the filter tests the source.
    if chars::protection(&prot) & chars::PROTECTION_CHOSEN != 0 {
        crate::chosen::fill_cx(g, &mut cx);
    }
    match source {
        Some(s) => chars::protected_from(prog, ch.chars_spill, &prot, &s, ev.a, &cx),
        // No source image: only protection from everything (CR 702.16j) holds.
        None => chars::protection(&prot) & chars::PROTECTION_EVERYTHING != 0,
    }
}
