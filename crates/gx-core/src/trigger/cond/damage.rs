//! The amount of damage a damage event must have (CR 120.3, 603.2): "whenever this creature is
//! dealt 3 or more damage". The damage dealt at once is one batch of `DamageDealt` rows, one for
//! each source and recipient (CR 510.2).
//!
//! The rows after the event are the ones read, so the first row of a recipient (or of a source)
//! sees all its damage and a later one a part of it. With "at least" a later row holds only when
//! the first did, and joins that row's one trigger (`crate::trigger::dmgtrig`).
//!
//! The amount of an explore is the kind of the card it revealed (`act_kind::EXPLORED`), that of a die its result
//! (CR 706.2).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::spell::{Cond, cond};
use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K};

/// Whether the damage of `ev`, with that of the rows `later` of its batch for a kind that sums
/// over the recipient or the source, compares with the row's number.
#[cold]
#[inline(never)]
pub(super) fn holds(c: &Cond, ev: &Event, later: &[Event]) -> bool {
    // CR 701.44a, 706.2: which card an explore revealed, or the result of a roll, is the amount of its event.
    let told = match ev.event_kind() {
        Some(K::Act) if ev.cause == act_kind::EXPLORED || act_kind::counts(ev.cause) => Some(ev.b),
        // CR 606.4, 603.4: the loyalty counters removed to activate it (`trigger::activated::heard`).
        Some(K::Act) if ev.cause == act_kind::ACTIVATED => Some(ev.c() >> 8),
        Some(K::Chance) => Some(gx_view::repl_index::chance::result(ev)),
        _ => None,
    };
    if let Some(n) = told {
        return super::compare(n.min(i32::MAX as u32) as i32, c.cmp, c.value);
    }
    if ev.event_kind() != Some(K::DamageDealt) {
        return false;
    }
    // Engine point (CR 510.2, 603.2c): one source's part is all the damage there is.
    let alone = gx_state::mutant::on("event-damage-reads-one-source");
    let same = |x: &Event| match c.kind {
        cond::EVENT_DAMAGE_TO => x.b == ev.b,
        cond::EVENT_DAMAGE_BY => x.a == ev.a,
        _ => false,
    };
    let more: u32 = (later.iter())
        .filter(|x| !alone && x.event_kind() == Some(K::DamageDealt) && same(x))
        .map(Event::c)
        .fold(0, u32::saturating_add);
    let n = ev.c().saturating_add(more);
    super::compare(n.min(i32::MAX as u32) as i32, c.cmp, c.value)
}
