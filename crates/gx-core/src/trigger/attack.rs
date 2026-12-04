//! `gx-core::trigger::attack`: the defender test of an attack trigger row
//! (CR 508.3a).
//!
//! "Whenever a creature attacks you" and "whenever a creature attacks you or a
//! planeswalker you control" are one `On::Attacks` row whose `seat` byte
//! carries [`seat::DEFENDER`], plus [`seat::WALKERS`] for the second wording
//! (`gx-compile::layout::trigger_row`). A `DeclareAttacker` event names its
//! target in `b` (a seat index or the attacked permanent's `ObjRef`) and the
//! defending seat plus one in `c` (`03`, `02` "Observed events"): a seat target
//! answers only the row of its own seat, and a permanent only the row that
//! names planeswalkers too, when it is a planeswalker that seat controls (a
//! battle is not, CR 310.9d, 508.3a; the same split as
//! `control::combat::checks`' `AttackingYouOrYours`).
//!
//! A row without either bit is a plain "whenever a creature attacks" and
//! ignores the target, so it is never tested here.
//!
//! Cost: a seat target reads no `chars`; a permanent target reads the slot and
//! its characteristics once, and only for a row that carries a bit.

use super::{Seen, slot_of};
use crate::control::combat::ty;
use crate::exec::SEAT_LIMIT;
use gx_prog::spell::seat;
use gx_state::event::{EmitStore, Event};
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

/// What an attacker is attacking (CR 508.1b): a seat, or a planeswalker or
/// battle and the seat that defends it (CR 506.3b, 310.9d).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Defender {
    /// A player seat.
    Seat(u8),
    /// A planeswalker or battle: the seat that defends it, and whether it is a
    /// planeswalker, which "or a planeswalker you control" covers (CR 508.3a).
    Permanent {
        /// The defending seat (CR 506.3b).
        seat: u8,
        /// It is a planeswalker, not a battle.
        walker: bool,
    },
}

/// Whether a row whose `seat` byte is `fl` accepts defender `d` for a trigger
/// controlled by `ctl` (CR 508.3a).
pub(super) fn accepts(fl: u8, d: Defender, ctl: u8) -> bool {
    match d {
        // "attacks you": the seat itself, for either wording.
        Defender::Seat(s) => fl & seat::DEFENDER != 0 && s == ctl,
        // "or a planeswalker you control": its own word; a battle that seat
        // defends is not one (CR 310.9d).
        Defender::Permanent { seat: s, walker } => {
            fl & (seat::DEFENDER | seat::WALKERS) == seat::DEFENDER | seat::WALKERS
                && s == ctl
                && walker
        }
    }
}

/// The defender the `DeclareAttacker` event at `at` names, or `None` when the
/// target is not resolvable (a departed permanent, whose attack is still the
/// event's, CR 508.1k): `b` below [`SEAT_LIMIT`] is a seat, anything else an
/// object; `c` is the defending seat plus one, else the object's controller.
pub(super) fn defender_of<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    at: &Seen<'_>,
) -> Option<Defender> {
    let ev: &Event = at.ev;
    if ev.b < SEAT_LIMIT {
        return u8::try_from(ev.b).ok().map(Defender::Seat);
    }
    let si = slot_of(g, ev.b)?;
    let ch = chars::get(&d.view(), si)?;
    let seat = match u8::try_from(ev.c().checked_sub(1)?) {
        Ok(s) => s,
        Err(_) => ch.controller(),
    };
    Some(Defender::Permanent {
        seat,
        walker: chars::types(&ch) & ty::PLANESWALKER != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::{Defender, accepts};
    use gx_prog::spell::seat;

    /// "attacks you": the controller's own seat only.
    #[test]
    fn a_seat_defender_is_the_controller() {
        let you = seat::DEFENDER;
        let walkers = seat::DEFENDER | seat::WALKERS;
        assert!(accepts(you, Defender::Seat(2), 2));
        assert!(!accepts(you, Defender::Seat(1), 2));
        assert!(accepts(walkers, Defender::Seat(2), 2));
        // A plain "whenever a creature attacks" row carries no bit.
        assert!(!accepts(seat::ANY, Defender::Seat(2), 2));
    }

    /// "or a planeswalker you control" is its own wording: a planeswalker
    /// answers only the row that names one, and a battle answers neither.
    #[test]
    fn a_planeswalker_defender_needs_its_own_word() {
        let you = seat::DEFENDER;
        let walkers = seat::DEFENDER | seat::WALKERS;
        let walker = Defender::Permanent {
            seat: 2,
            walker: true,
        };
        let battle = Defender::Permanent {
            seat: 2,
            walker: false,
        };
        assert!(accepts(walkers, walker, 2));
        assert!(!accepts(you, walker, 2));
        assert!(!accepts(walkers, battle, 2));
        // Another seat's planeswalker is not the controller's.
        assert!(!accepts(walkers, walker, 1));
    }
}
