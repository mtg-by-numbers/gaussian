//! Meld-entry helpers and battlefield face-down blocks for `act::entering`
//! (CR 701.42a, 712.13, 713.5c, 713.6, 713.7, 731.2j, 614.12).

use gx_state::event::emit::{face_change, kind_of};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::ce::part::layout;
use gx_view::derive::Program;

use super::{Scan, made, made_ref};

#[inline]
pub(crate) fn is_meld_face(ev: &Event) -> bool {
    kind_of(ev.kind) == Some(K::SetFace) && ev.cause == face_change::MELD
}

#[inline]
pub(crate) fn is_meld_cease(ev: &Event) -> bool {
    kind_of(ev.kind) == Some(K::ZoneMove) && ev.cause == Cause::Cease as u8 && ev.b != 0
}

#[inline]
pub(super) fn is_child_after_move(ev: &Event) -> bool {
    matches!(kind_of(ev.kind), Some(K::Attach | K::TurnFaceDown)) || is_meld_face(ev)
}

/// Melded `(card, face)` of a `SetFace{MELD}` naming `ZoneMove{Cause::Meld}`'s target.
#[inline]
pub(crate) fn face(rows: &[Event], ev: &Event) -> Option<(u16, u8)> {
    if ev.cause != Cause::Meld as u8 || rows.len() <= 1 {
        return None;
    }
    let me = made_ref(ev);
    rows.iter()
        .find(|r| is_meld_face(r) && r.a == me)
        .map(|r| ((r.c() & 0xFFFF) as u16, ((r.c() >> 16) & 0xFF) as u8))
}

#[inline]
pub(super) fn names_made<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    at: usize,
    ev: &Event,
) -> bool {
    (is_meld_face(ev) && made(g, rows, at, ev.a)) || (is_meld_cease(ev) && made(g, rows, at, ev.b))
}

#[inline(always)]
pub(super) fn scan_non_move<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> u8 {
    if blocked_face_down(g, prog, ev) {
        Scan::STRANDED
    } else {
        0
    }
}

/// CR 712.13, 713.7, 731.2j: double-faced, meld-card, and piled battlefield
/// permanents cannot be turned face down.
#[inline(always)]
pub(super) fn blocked_face_down<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> bool {
    kind_of(ev.kind) == Some(K::TurnFaceDown) && blocked_face_down_cold(g, prog, ev)
}

#[cold]
#[inline(never)]
fn blocked_face_down_cold<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> bool {
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| {
            s.zone == bf
                && (s.pile != 0
                    || matches!(
                        prog.layout(s.card),
                        layout::MELD | layout::TRANSFORMING | layout::MODAL
                    ))
        })
}
