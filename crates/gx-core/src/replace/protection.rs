//! Protection's damage prevention (CR 702.16e) in phase 1 of the
//! replacement path (07 "Algorithms").
//!
//! Protection from a quality is a prevention effect that is always on: a
//! staged `DamageDealt` to a permanent whose `chars` entry has protection
//! from one of the source's colours is prevented before any index entry
//! is probed. It prevents all of it, so its order among the other
//! prevention and replacement effects (616.1) cannot change the result,
//! except against "can't be prevented" (614.17), which is not built.
//!
//! Cost: one `chars` read of the damaged permanent per `DamageDealt` row
//! probe (a byte compare: zero protection costs nothing more); the
//! source's colours are read only when that byte is set. A game with no
//! protection reads one zero byte per damage row.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_view::chars;
use gx_view::derive::View;

/// The colours byte's W U B R G bits (02-signature).
const COLOURS: u8 = 0x1f;

/// Whether protection prevents all of `ev` (CR 702.16e): a `DamageDealt`
/// to a live permanent protected from one of its source's colours, reading
/// last known information held by the resolving stack ability when the
/// source has left its zone (CR 113.7a, 608.2h).
pub(super) fn prevents<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, ev: &Event) -> bool {
    if ev.event_kind() != Some(K::DamageDealt) || ev.b < crate::exec::SEAT_LIMIT {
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
    let raw = chars::get(ch, usize::from(to)).map_or(0, |e| chars::protection(&e));
    // CR 702.16j: protection from everything prevents all damage from any source.
    if raw & chars::PROTECTION_EVERYTHING != 0 {
        return true;
    }
    let p = raw & COLOURS;
    if p == 0 {
        return false;
    }
    src_slot
        .and_then(|s| chars::get(ch, usize::from(s)))
        .or_else(|| {
            // CR 608.2h, 702.16e: a source that has left reads its last known
            // information, a departed target's row included (400.7).
            (ev.a != 0)
                .then(|| crate::act::held_lki(g, None, ev.a))
                .flatten()
        })
        .is_some_and(|e| chars::colours(&e) & p != 0)
}
