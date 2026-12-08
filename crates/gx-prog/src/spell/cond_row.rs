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

    /// The tally or per-turn link id a [`cond::TALLY_NTH`],
    /// [`cond::TURN_HISTORY`] or [`cond::OBJ_TURN_NTH`] row carries in its
    /// filter slot; `None` for any other condition or a filter that carries no
    /// id.
    pub const fn tally_id(&self) -> Option<u16> {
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

/// "The Nth time this turn [this object] ..." (CR 603.2): per-turn link id
/// `link` on the event's object, compared by `cmp` (a `crate::filter::cmp`
/// code) with `n`, read after the event.
pub const fn obj_turn_nth(link: u16, cmp: u8, n: i16) -> Cond {
    tally_row(cond::OBJ_TURN_NTH, link, cmp, n)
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
