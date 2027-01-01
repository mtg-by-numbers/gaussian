//! The value of a [`link::DONE_THIS_TURN`] row: what happened to one object this turn, a bit each. Every
//! reader and writer of the row goes through [`has`] and [`add`], so none takes the row's presence for its
//! own bit. The row belongs to that object: one that left and came back has none (CR 400.7).

use super::{link, link_value};
use gx_state::event::{EmitStore, Event, EventKind};

/// It became tapped (CR 701.26a, 603.2).
pub const TAPPED: u16 = gx_prog::spell::BECAME_TAPPED;
/// It can't be regenerated (CR 701.19c), from an effect that lasts for the turn (CR 611.2a).
pub const CANT_REGENERATE: u16 = 1 << 1;
/// A counter of any kind, a +1/+1 counter and a charge counter was put on it (CR 122.6).
pub const GOT_COUNTER: u16 = gx_prog::spell::GOT_COUNTER;
/// As [`GOT_COUNTER`]: a +1/+1 counter.
pub const GOT_PLUS_ONE: u16 = gx_prog::spell::GOT_PLUS_ONE;
/// As [`GOT_COUNTER`]: a charge counter.
pub const GOT_CHARGE: u16 = gx_prog::spell::GOT_CHARGE;
/// It was declared as a blocker (CR 509.1g), which a filter asks (`gx_view::chars::last_attack::done`).
pub const BLOCKED: u16 = gx_prog::spell::BLOCKED;
/// It became blocked (CR 509.1h), declared or by an effect; asked as [`BLOCKED`] is.
pub const WAS_BLOCKED: u16 = gx_prog::spell::WAS_BLOCKED;
/// It is an Attraction that was visited (CR 701.52a), so that the player's count of them has it once.
pub const VISITED: u16 = gx_prog::spell::WAS_VISITED;

/// Whether one of `bit` was noted on `obj` this turn.
pub fn has<G: EmitStore + ?Sized>(g: &mut G, obj: u32, bit: u16) -> bool {
    link_value(g, obj, link::DONE_THIS_TURN) & bit != 0
}

/// The row that notes the bits `bit` on `obj` beside what is noted already; `None` when they are there.
pub fn add<G: EmitStore + ?Sized>(g: &mut G, obj: u32, bit: u16) -> Option<Event> {
    let was = link_value(g, obj, link::DONE_THIS_TURN);
    (was | bit != was).then(|| {
        Event::new(EventKind::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(link::DONE_THIS_TURN) | u32::from(was | bit) << 16)
    })
}
