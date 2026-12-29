//! `gx-core::act::placed`: the cards that replacement effects put onto one end of a library at one time, whose owner
//! says in what order they go (CR 401.4, 614.1a).
//!
//! `replace::zone_redirect` stages a marker right behind each such move: a `Shuffle` row of the library's owner with
//! the card in `b` and a `cause` byte of its own. While two or more of them wait for one end of one library, the
//! batch waits at the entry stage of its `Replace` frame and the owner picks which card goes next
//! (`control::replace::entry::placing`). A marker that is alone, or whose card goes elsewhere after all (CR 616.1),
//! is dropped, so none is ever written. Nothing here allocates.

use gx_state::event::{Event, EventKind as K, SourceFlag};
use gx_state::zone::{self, Pos, pack_dest};

/// The `cause` byte of a marker row (a real `Shuffle` carries none, `act::shuffle`'s marker another).
const MARK: u8 = 0xa7;

/// The marker for `card`, on its way to one end of `seat`'s library.
pub(crate) const fn marker(batch: u16, seat: u8, card: u32) -> Event {
    Event::shuffle(batch, seat, 0x00ff_ffff, SourceFlag::Rng)
        .with_cause(MARK)
        .with_b(card)
}

/// Whether `ev` is a marker row.
#[inline(always)]
pub(crate) fn is(ev: &Event) -> bool {
    ev.kind == K::Shuffle as u8 && ev.cause == MARK
}

/// Whether `ev` moves `card` to an end of `seat`'s library, and to which: its packed destination.
fn end(ev: &Event, seat: u8, card: u32) -> Option<u32> {
    let lib = zone::library(usize::from(seat));
    let to = ev.c();
    let there = to == pack_dest(lib, Pos::Top) || to == pack_dest(lib, Pos::Bottom);
    (ev.kind == K::ZoneMove as u8 && ev.a == card && there).then_some(to)
}

/// Where the card of marker `mark` goes among `rows`, `None` when it goes elsewhere now.
pub(crate) fn goes(rows: impl Iterator<Item = Event>, mark: &Event) -> Option<u32> {
    let mut to = None;
    for r in rows {
        if r.kind == K::ZoneMove as u8 && r.a == mark.b {
            to = end(&r, mark.seat(), mark.b);
        }
    }
    to
}
