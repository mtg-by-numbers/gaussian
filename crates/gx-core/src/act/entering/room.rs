//! A Room that enters without a half cast (CR 709.5, 709.5a, 709.5d) has no door
//! unlocked, so it shows its shared type line, the card's face 3. A Room cast as
//! a half keeps that half's face. Cost: a flag test per move onto the battlefield.

use gx_state::event::emit::{cast_as, enter_face};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::ce::part::layout;
use gx_view::derive::Program;

/// The face of a Room's shared type line (`gx-compile::layout::compile_card`).
pub(super) const SHARED: u32 = 3;

/// Whether the move `ev` puts a Room onto the battlefield with no half cast.
#[inline]
pub(super) fn uncast<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ev: &Event) -> bool {
    if ev.event_kind() != Some(K::ZoneMove)
        || ev.cause == Cause::Cease as u8
        || ev.cause == Cause::Create as u8
        || !prog.has_rooms()
    {
        return false;
    }
    let r = g.regions();
    zone::unpack_dest(ev.c()).0 == zone::battlefield(r.n)
        && store::resolve(r.slots, ObjRef::from_u32(ev.a))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| {
                prog.layout(s.card) == layout::ROOM
                    && s.cast_as != cast_as::HALF
                    // Engine point (CR 709.5): the Room shows its halves.
                    && !gx_state::mutant::on("room-uncast-shows-halves")
            })
}

/// The [`Scan`](super::Scan) bit: some move enters a Room with no half cast.
pub(super) const FLAG: u8 = 64;

/// `ev` as staged: a Room entering with no half cast, when `scan` saw one,
/// takes the shared type line's face unless the move already names a face.
pub(super) fn staged<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    scan: bool,
) -> Event {
    if scan && ev.b & enter_face::FACE == 0 && uncast(g, prog, ev) {
        ev.with_b(ev.b | SHARED)
    } else {
        *ev
    }
}
