//! Grant-keyed rows for granted once-each-turn triggered abilities (CR 113.2c,
//! 602.5c, 613.7): each granted once-each-turn entry carries `(place << 13) | ts13`
//! in `TrigEntry.row`, with `place` in `1..=6` (disjoint from printed instance
//! numbers `0..0x1FFF` and from `NIL = 0xFFFF`).

use gx_prog::spell::{On, Trigger, this};
use gx_state::store::d08_triggers::TrigEntry;

use super::super::{ABILITY_RECORD, NIL, counters, entry_from, u16_at};
use super::Build;
use crate::ce::part::Program;

/// Low 13 bits of a grant row: the granting effect's timestamp bits (CR 613.7).
pub const GRANT_TS_MASK: u16 = 0x1FFF;

/// Whether `TrigEntry.row` carries a per-grant key (`place` in `1..=6` above 13
/// timestamp bits), rather than a printed instance index or [`NIL`].
#[inline]
pub const fn is_grant_row(row: u16) -> bool {
    let place = row >> 13;
    place >= 1 && place <= 6
}

/// Whether program trigger `t` carries the once-each-turn flag (CR 603.2h):
/// counters rows encode it in `counters::ONCE`, every other event row in
/// `this::ONCE_EACH_TURN`, and state triggers carry none.
#[inline]
pub(crate) fn is_once_each_turn(t: &Trigger<'_>) -> bool {
    if t.on == On::State {
        return false;
    }
    if t.on == On::Enter && t.this & counters::THIS != 0 {
        t.this & counters::ONCE != 0
    } else {
        t.this & this::ONCE_EACH_TURN != 0
    }
}

/// The inclusive routine range of the printed/granted "or" trigger that shares
/// `ability`'s once-each-turn limit (CR 603.2h, `Program::once_with_prev`).
fn limit_group_bounds(prog: &dyn Program, ability: u16) -> (u16, u16) {
    if ability >= ABILITY_RECORD {
        return (ability, ability);
    }
    let (mut lo, mut hi) = (ability, ability);
    while prog.once_with_prev(lo) && lo > 0 {
        lo -= 1;
    }
    while hi < ABILITY_RECORD - 1 && prog.once_with_prev(hi + 1) {
        hi += 1;
    }
    (lo, hi)
}

/// Assigns `TrigEntry.row` for a granted once-each-turn entry of slot `si` whose
/// granting effect had low timestamp bits `ts13` (CR 113.2c, 602.5c, 613.7).
/// Mates of one "or" trigger at the same timestamp share one key; distinct
/// abilities at the same timestamp take consecutive places `1..=6`, falling back
/// to the count-based instance index only past 6.
pub(super) fn grant_row(
    b: &Build<'_>,
    prog: &dyn Program,
    e: &TrigEntry,
    si: usize,
    ts13: u16,
) -> u16 {
    // Engine point (CR 113.2c, 602.5c): forgets the giver and counts instances.
    if gx_state::mutant::on("granted-limit-forgets-giver") {
        return b.instance(e, si);
    }
    let ts13 = ts13 & GRANT_TS_MASK;
    let (lo, hi) = limit_group_bounds(prog, e.ability);
    let (mut used, mut mate_places, mut same_places) = (0u8, 0u8, 0u8);
    let mut i = u16_at(b.buf, b.lay.by_object() + 2 * si);
    while i != NIL {
        let at = TrigEntry::SIZE * usize::from(i);
        if let Some(o) = b.buf.get(at..at + TrigEntry::SIZE).map(entry_from)
            && is_grant_row(o.row)
            && o.row & GRANT_TS_MASK == ts13
        {
            let p = (o.row >> 13) as u8;
            used |= 1 << p;
            if o.ability == e.ability {
                same_places |= 1 << p;
            } else if o.ability >= lo && o.ability <= hi {
                mate_places |= 1 << p;
            }
        }
        i = u16_at(b.buf, b.lay.next() + 2 * usize::from(i));
    }
    let share = mate_places & !same_places;
    let place = if share != 0 {
        share.trailing_zeros() as u16
    } else {
        match (1u16..=6).find(|&p| used & (1 << p) == 0) {
            Some(p) => p,
            None => return b.instance(e, si),
        }
    };
    (place << 13) | ts13
}
