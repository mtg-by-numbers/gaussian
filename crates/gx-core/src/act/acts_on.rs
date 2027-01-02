//! `gx-core::act::acts_on`: an act of one object on another, "this creature crews a Vehicle" (CR 603.2): one event
//! form for all of them, an `Act` whose cause says which ([`act_kind`]), written only for a program that hears one.
//!
//! Design: [03-events-journal.md](../../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::acts_on as id;
use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K};
use gx_view::derive::Program;

const _: () = assert!(
    id::CREWS == act_kind::CREWS
        && id::SADDLES == act_kind::SADDLES
        && id::ENLISTS == act_kind::ENLISTS
        && id::REVEALS_DRAWN == act_kind::REVEALS_DRAWN
        && id::PERMISSION_USED == act_kind::PERMISSION_USED
        && id::EVOLVED == act_kind::EVOLVED
        && id::VISITED == act_kind::VISITED
        && id::STICKERED == act_kind::STICKERED
        && id::NAME_STICKERED == act_kind::NAME_STICKERED
        && id::ART_STICKERED == act_kind::ART_STICKERED
        && id::ABILITY_STICKERED == act_kind::ABILITY_STICKERED
);

/// Whether some trigger of the program hears an act that is written only then.
#[inline]
pub(crate) fn heard(prog: &dyn Program) -> bool {
    prog.side_flags() & gx_prog::side::flag(gx_prog::side::ACTS_ON) != 0
        // Engine point (CR 603.2): wrong, no act of one object on another is written.
        && !gx_state::mutant::on("act-on-another-unwritten")
}

/// The event that `by` does `kind` to `to`, for an ability or an attack of `seat`.
pub(crate) fn event(kind: u8, seat: u8, (by, to): (u32, u32)) -> Event {
    Event::new(K::Act, 0)
        .with_cause(kind)
        .with_seat(seat)
        .with_a(by)
        .with_b(to)
}
