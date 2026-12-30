//! `gx-prog::spell::cond_row`: the [`Cond`] row of a trigger's intervening "if"
//! and its tally builders (CR 603.4).

use super::cond;
use crate::filter::Filter;

/// An intervening "if" a trigger tests when its event occurs (CR 603.4).
/// Not a field of [`Trigger`] (it holds a whole [`Filter`], and every
/// trigger read copies its record): the program answers it by routine
/// (`gx_view::ce::part::Program::trigger_cond`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cond {
    /// A [`cond`] kind.
    pub kind: u8,
    /// What a counted or tested object must be ([`Filter::ANY`] for none).
    pub filter: Filter,
    /// The comparison of a count with `value` (`crate::filter::cmp`).
    pub cmp: u8,
    /// The number a count is compared with.
    pub value: i16,
}

impl Cond {
    /// No condition: the trigger tests nothing more.
    pub const NONE: Cond = Cond {
        kind: cond::NONE,
        filter: Filter::ANY,
        cmp: 0,
        value: 0,
    };

    /// The tally id a [`cond::TALLY_NTH`] or [`cond::TURN_HISTORY`] row (or a
    /// mana-spent row's query) carries in its filter slot; `None` for any
    /// other condition or a filter that carries no id. A [`cond::OBJ_TURN_NTH`]
    /// row's id is a link id, never a tally (some link ids carry the bits of
    /// a watch's local id): its own is [`Cond::link_id`].
    pub const fn tally_id(&self) -> Option<u16> {
        if self.kind == cond::OBJ_TURN_NTH {
            return None;
        }
        self.slot_id()
    }

    /// The per-turn link id a [`cond::OBJ_TURN_NTH`] row carries in its
    /// filter slot; `None` for any other condition.
    pub const fn link_id(&self) -> Option<u16> {
        if self.kind != cond::OBJ_TURN_NTH {
            return None;
        }
        self.slot_id()
    }

    /// The id the filter slot carries, if it carries one.
    const fn slot_id(&self) -> Option<u16> {
        let c = &self.filter.clauses[0];
        if self.filter.n == 1 && c.mask == 0 && c.want <= u16::MAX as u128 {
            Some(c.want as u16)
        } else {
            None
        }
    }
}

/// "The Nth time this turn" (CR 603.2): tally `id` of [`tally`], counted after
/// the event, compared equal with `n`. The tally id sits in the filter slot
/// (a [`Cond`] has no number field to spare) and `n` in
/// [`value`](Cond::value); nothing tests that filter.
pub const fn tally_nth(id: u16, n: i16) -> Cond {
    tally_row(cond::TALLY_NTH, id, crate::filter::cmp::EQ, n)
}

/// "If a creature died this turn" (CR 603.4, 500.4): tally `id` (a
/// [`tally`] id, with [`tally::EVERY_SEAT`] for every seat's sum) compared by
/// `cmp` (a `crate::filter::cmp` code) with `n` when the event occurs.
pub const fn turn_history(id: u16, cmp: u8, n: i16) -> Cond {
    tally_row(cond::TURN_HISTORY, id, cmp, n)
}

/// The per-turn link id on an object counting how many times it was declared
/// as an attacker this turn (CR 508.1, 508.4, 603.2), read by
/// `cond::OBJ_TURN_NTH`. It is not a seat tally: it is the id of
/// `gx_core::marks::link::ATTACKS_TURN`, restated here because `gx-compile`
/// has no `gx-core` edge (pinned by gx-core's `marks_registry` test).
pub const ATTACKS_TURN: u16 = 0x7E07;
/// "The Nth time this turn [this object] ..." (CR 603.2): per-turn link id
/// `link` on the event's object, compared by `cmp` (a `crate::filter::cmp`
/// code) with `n`, read after the event.
pub const fn obj_turn_nth(link: u16, cmp: u8, n: i16) -> Cond {
    tally_row(cond::OBJ_TURN_NTH, link, cmp, n)
}

/// The per-turn link id on a permanent holding which seats controlled a spell or ability that targeted it
/// this turn, a bit each (CR 601.2c, 115.1): `gx_core::marks::link::TARGETED_TURN`, restated here as
/// [`ATTACKS_TURN`] is. Written only in a program that has a [`first_targeted`] row.
pub const TARGETED_TURN: u16 = 0x7E91;
/// "For the first time each turn" of a permanent that becomes a target (CR 603.2), whatever its own
/// abilities were before: of a spell or ability of any player, or (`seat`) of the event's player.
pub const fn first_targeted(seat: bool) -> Cond {
    obj_turn_nth(TARGETED_TURN, crate::filter::cmp::EQ, seat as i16)
}

/// The per-turn link id on an object holding what happened to it this turn, a bit each:
/// `gx_core::marks::link::DONE_THIS_TURN`, restated here as [`ATTACKS_TURN`] is. An
/// [`cond::OBJ_TURN_NTH`] row of it is a [`first_time`] row, which names its bit.
pub const DONE_THIS_TURN: u16 = 0x7E93;
/// The bit of [`DONE_THIS_TURN`] that says that the permanent became tapped (CR 701.26a). Written only in a
/// program that has a [`first_tapped`] row ([`crate::rare::FIRST_TAP`]).
pub const BECAME_TAPPED: u16 = 1;
/// The bits of [`DONE_THIS_TURN`] that say that a counter, a +1/+1 counter and a charge counter was put on
/// the permanent (CR 122.6). Written only in a program with a [`first_time`] row of one of them
/// ([`crate::rare::FIRST_COUNTER`]).
pub const GOT_COUNTER: u16 = 1 << 2;
/// As [`GOT_COUNTER`]: a +1/+1 counter.
pub const GOT_PLUS_ONE: u16 = 1 << 3;
/// As [`GOT_COUNTER`]: a charge counter.
pub const GOT_CHARGE: u16 = 1 << 4;
/// The bit of [`DONE_THIS_TURN`] that says that the creature was declared as a blocker (CR 509.1g). Written
/// only in a program with a filter that asks ([`crate::side::DONE_THIS_TURN`]).
pub const BLOCKED: u16 = 1 << 6;
/// As [`BLOCKED`]: the creature became blocked (CR 509.1h).
pub const WAS_BLOCKED: u16 = 1 << 7;
/// It, an Attraction, was visited this turn (CR 701.52a): noted only for [`super::tally::edge::VISITED`].
pub const WAS_VISITED: u16 = 1 << 5;
/// "For the first time each turn" of the event's permanent (CR 603.2): `bit` of [`DONE_THIS_TURN`], which
/// the row holds as its value, is not noted from an earlier time, as this one is noted after the rows are
/// heard.
pub const fn first_time(bit: u16) -> Cond {
    obj_turn_nth(DONE_THIS_TURN, crate::filter::cmp::EQ, bit as i16)
}
/// "If it's the first time that permanent has become tapped this turn" (CR 603.2).
pub const fn first_tapped() -> Cond {
    first_time(BECAME_TAPPED)
}

/// Mana spent to cast the source (or with `mana_spent::EVENT_SUBJECT`, the
/// triggering event's subject) compared by `cmp` with `n` (CR 601.2h, 207.2c,
/// 603.4): `id` carries the `mana_spent` query byte in its low byte and
/// `EVENT_SUBJECT` in bit 8.
pub const fn mana_spent(id: u16, cmp: u8, n: i16) -> Cond {
    tally_row(cond::MANA_SPENT, id, cmp, n)
}

/// A row of kind `kind` carrying tally `id` in its filter slot.
const fn tally_row(kind: u8, id: u16, cmp: u8, n: i16) -> Cond {
    let none = crate::filter::Clause {
        mask: 0,
        want: 0,
        patch: crate::filter::patch::NONE,
    };
    Cond {
        kind,
        filter: Filter {
            clauses: [
                crate::filter::Clause {
                    want: id as u128,
                    ..none
                },
                none,
                none,
                none,
            ],
            n: 1,
            ..Filter::ANY
        },
        cmp,
        value: n,
    }
}
