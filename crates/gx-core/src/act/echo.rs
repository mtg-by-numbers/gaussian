//! `gx-core::act::echo`: the "echo due" mark (CR 702.30a, 603.4).
//!
//! "At the beginning of your upkeep, if this permanent came under your
//! control since the beginning of your last upkeep, sacrifice it unless you
//! pay its echo cost." The memory "came under your control since your last
//! upkeep" is a links-pool record of the permanent: link
//! [`ECHO_LINK`](crate::control::activate::ECHO_LINK), value
//! `(seat + 1) | ASKED << 4`. It is written, `ASKED` clear, when a permanent
//! whose face carries the entry flag [`gx_prog::enter::flags::ECHO`] enters
//! and again, with the new seat, when its control changes. When the echo
//! trigger is put on the stack the mark's `ASKED` bit is set ([`ask`]), so
//! the question is asked once per gain whether the trigger resolves, is
//! countered or never resolves. Nothing clears the mark: it is freed with
//! its object (CR 400.7).
//!
//! Cost: one flag test per entering permanent and per control change; the
//! condition scans the link rows only for an echo source.

use gx_prog::enter::flags;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::Program;

use crate::control::activate::ECHO_LINK;
use crate::control::{Ctx, GameStore, StepError};

/// The mark's "asked" bit: the echo trigger was put since the gain.
pub const ASKED: u16 = 1 << 4;

/// Mask of the controller + 1 in a mark's value.
const SEAT_MASK: u16 = 15;

/// Whether the face `(card, face)` carries the echo entry flag.
pub fn is_echo(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.has_entries() && prog.entry(card, face).flags & flags::ECHO != 0
}

/// The mark's value for controller `seat`.
const fn value(seat: u8, asked: bool) -> u32 {
    (seat as u32 + 1) | if asked { ASKED as u32 } else { 0 }
}

/// The `LinkSet` row of `obj`'s mark for controller `seat` (CR 702.30a).
pub fn mark_row(obj: u32, seat: u8, asked: bool, batch: u16) -> Event {
    Event::new(K::LinkSet, batch)
        .with_a(obj)
        .with_b(u32::from(ECHO_LINK) | value(seat, asked) << 16)
}

/// Whether `ev` is an echo mark row (staged with a move that makes its
/// object).
pub(crate) fn is_mark(ev: &Event) -> bool {
    ev.event_kind() == Some(K::LinkSet) && ev.b as u16 == ECHO_LINK
}

/// The mark value of live object `obj`, if it has one.
fn mark_of<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<u16> {
    let r = g.regions();
    let len = r.links.len();
    for (w, &word) in r.links_free.iter().enumerate() {
        let mut live = !word;
        while live != 0 {
            let i = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            if i >= len {
                return None;
            }
            if let Some(rec) = r.links.get(i)
                && rec.owner == obj
                && rec.link == ECHO_LINK
            {
                return Some(rec.value);
            }
        }
    }
    None
}

/// Whether `obj`'s echo is due for `ctl` (CR 702.30a): it is a live,
/// phased-in permanent controlled by `ctl` whose mark names `ctl` and has not
/// been asked.
pub fn due<G: EmitStore + ?Sized>(g: &mut G, obj: u32, ctl: u8) -> bool {
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let on = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| {
            s.zone == bf && s.status & status::PHASED_OUT == 0 && s.controller() == ctl
        });
    on && mark_of(g, obj).is_some_and(|v| v & SEAT_MASK == u16::from(ctl) + 1 && v & ASKED == 0)
}

/// Records that the echo question was asked for `obj` (its trigger was put,
/// CR 702.30a): the mark keeps its seat and gains `ASKED`. Nothing is written
/// for a source that has left (CR 400.7) or has no mark.
pub fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    batch: u16,
) -> Result<(), StepError> {
    if gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(obj)).is_none() {
        return Ok(());
    }
    let Some(v) = mark_of(cx.g, obj) else {
        return Ok(());
    };
    let Some(seat) = ((v & SEAT_MASK) as u8).checked_sub(1) else {
        return Ok(());
    };
    cx.emit_with(&mark_row(obj, seat, true, batch), &[])?;
    Ok(())
}
