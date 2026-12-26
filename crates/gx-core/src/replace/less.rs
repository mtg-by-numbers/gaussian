//! `gx-core::replace::less`: replacements that make less of an event (CR 614.1a):
//! damage minus a number or halved, and a gain of life that becomes a loss of
//! that much (`gx_view::repl_index::less`). Damage taken off this way is not
//! prevented (CR 615.1a), and none left is no damage at all (CR 120.8).

use super::{Affected, Rows, affected, amount, result, with_amount};
use gx_prog::repl::drawn;
use gx_prog::repl::less::{self, LOSE_THAT_MUCH};
use gx_state::event::{Event, EventKind as K};
use gx_view::repl_index::routine;

/// Applies routine `id` to row `at` when it is one of these; `None` for any other.
#[inline]
pub(super) fn apply(rows: &mut Rows<'_>, at: usize, ev: &Event, id: u16) -> Option<u8> {
    // A plain number is the life gained in place of the event.
    let of_life = routine::form(id) == routine::GAIN_INSTEAD && routine::arg(id) >= drawn::AND_LOSE;
    let of_damage = matches!(routine::form(id), routine::ADD | routine::MULTIPLY)
        && routine::arg(id) & less::LESS != 0;
    if !of_life && !of_damage {
        return None;
    }
    changed(rows, at, ev, id)
}

/// [`apply`] once the argument is one of these.
#[cold]
#[inline(never)]
fn changed(rows: &mut Rows<'_>, at: usize, ev: &Event, id: u16) -> Option<u8> {
    let to = match ev.event_kind()? {
        K::DamageDealt => {
            // Engine point (CR 614.1a): the reduction is not applied.
            let n = if gx_state::mutant::on("damage-not-lessened") {
                amount(ev)
            } else {
                less::left(id, amount(ev))?
            };
            with_amount(ev, n)
        }
        K::Draw => return super::drawn::apply(rows, at, ev, routine::arg(id)),
        K::GainLife if routine::arg(id) == LOSE_THAT_MUCH => {
            let Affected::Seat(seat) = affected(ev) else {
                return None;
            };
            Event::lose_life(ev.batch, seat, amount(ev), 0)
        }
        _ => return None,
    };
    if amount(&to) == 0 {
        rows.remove(at);
        return Some(result::SKIPPED);
    }
    *rows.ev.get_mut(at)? = to;
    Some(result::MODIFIED)
}
