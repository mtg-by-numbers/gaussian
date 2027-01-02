//! `gx-compile::layout::counters`: the marker bits and row helpers of a
//! counters-put trigger (`TriggerEvent::CountersPut`, CR 603.2, 122.1a).
//!
//! A +1/+1 or -1/-1 row keeps `On::Enter` as an inert carrier (any other is
//! `On::Counter`), and these `this` bits name the event and the counter kind;
//! `gx-view::trig_index` maps them to `K::AddCounters` and its qualifier.
//! `EACH`, `MINUS` and `ONCE` reuse the bit of a move from a graveyard, the
//! damage row's `PER_RECIPIENT` bit and the batch bit on a row `THIS` marks as
//! counters: no such row is a move, damage or a batch.

use crate::filter::{Refusal, Subtypes};
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Counter;

/// This event is counters being put, not damage.
pub const THIS: u8 = 0x10;
/// The counter is -1/-1; clear for +1/+1 (CR 122.1a).
pub const MINUS: u8 = 0x20;
/// "This ability triggers only once each turn" (CR 603.2h).
pub const ONCE: u8 = 0x40;
/// Each counter put is an occurrence of its own (CR 603.2c), on a placement row;
/// a removal row says so by its [`MODE`] code.
pub const EACH: u8 = 0x04;
/// The event is the last counter of the kind being removed, not a placement
/// (CR 603.2, 122.1, 702.63a); the kind is always time. With a nonzero
/// [`MODE`] code it is any removal instead ([`removal_bits`]).
pub const LAST: u8 = 0x80;
/// The three bits of a removal row's mode code, low bit first: on a row no
/// zone move or batch reads (`gx-view::trig_index::last` reads the same).
pub const MODE: [u8; 3] = [0x04, 0x08, 0x20];

/// Whether `ev` with the count `nth` is "for the first time each turn" of the permanent that counters are put
/// on (CR 603.2), which the row's condition asks and no once-each-turn mark says.
pub(super) fn first(ev: &TriggerEvent, nth: Option<u8>, once: bool) -> bool {
    nth == Some(1) && !once && matches!(ev, TriggerEvent::CountersPut { .. })
}

/// The count of the once-each-turn mark: none for a "for the first time each turn" ([`first`]).
pub(super) fn limit(ev: &TriggerEvent, nth: Option<u8>, once: bool) -> Option<u8> {
    nth.filter(|_| !first(ev, nth, once))
}

/// What a [`first`] row asks for (`spell::first_time`): the kinds of counters that are noted. A row that names
/// who puts them would ask for that player's first time: refused.
pub(super) fn first_bit(ev: &TriggerEvent) -> Result<u16, Refusal> {
    use gx_prog::spell::{GOT_CHARGE, GOT_COUNTER, GOT_PLUS_ONE};
    let TriggerEvent::CountersPut { counter, by, .. } = ev else {
        return Err("engine:first counters trigger".into());
    };
    match counter {
        _ if by.is_some() => Err("engine:first counters of a player".into()),
        None => Ok(GOT_COUNTER),
        Some(Counter::PlusOne) => Ok(GOT_PLUS_ONE),
        Some(Counter::Charge) => Ok(GOT_CHARGE),
        Some(_) => Err("engine:first counters of another kind".into()),
    }
}

/// The counter-pool id of a placement `ev` that is an [`On::Counter`] row, which these marks do not
/// name (CR 122.6): any kind but +1/+1 and -1/-1 (CR 122.1a), the Nth counter, every kind
/// ([`On::ANY_COUNTER`]), and any kind at all on a row that triggers once for a batch of objects or
/// reads the object, `grouped` (the marks have the bits of both).
fn own_row(ev: &TriggerEvent, grouped: bool, st: &Subtypes) -> Option<Result<u8, Refusal>> {
    use gx_prog::spell::On;
    let (counter, marked) = match ev {
        TriggerEvent::CountersPut { counter, .. } => (*counter, !grouped),
        TriggerEvent::EachCounterPut { counter, .. } => (Some(*counter), !grouped),
        TriggerEvent::NthCounterPut { counter, .. } => (Some(*counter), false),
        _ => return None,
    };
    match counter {
        None => Some(Ok(On::ANY_COUNTER)),
        Some(Counter::PlusOne | Counter::MinusOne) if marked => None,
        Some(kind) => Some(crate::routine::counter::of(kind, st)),
    }
}

/// Whether `ev` is a counters row, refusing the shapes the engine cannot run:
/// a batch of anything but one or more counters put, and a count above one.
pub(super) fn marks(
    ev: &TriggerEvent,
    batch: bool,
    nth: Option<u8>,
    st: &Subtypes,
) -> Result<bool, Refusal> {
    let plain = own_row(ev, batch, st).is_some();
    let counters = !plain
        && matches!(
            ev,
            TriggerEvent::CountersPut { .. }
                | TriggerEvent::EachCounterPut { .. }
                | TriggerEvent::LastCounterRemoved { .. }
                | TriggerEvent::CountersRemoved { .. }
        );
    if batch && (counters || plain && !matches!(ev, TriggerEvent::CountersPut { .. })) {
        return Err("engine:batch counters trigger".into());
    }
    if counters && nth.is_some_and(|n| n != 1) {
        return Err("engine:counters trigger limit".into());
    }
    Ok(counters)
}

/// The event of the counters row `ev` on `on`, and whether it is still a `marked` one, when its
/// body reads the object the counters are put on (`group`).
pub(super) fn grouped(
    ev: &TriggerEvent,
    on: gx_prog::spell::On,
    (group, marked): (bool, bool),
    st: &Subtypes,
) -> Result<(gx_prog::spell::On, bool), Refusal> {
    let own = own_row(ev, true, st)
        .filter(|_| group && marked)
        .transpose()?;
    Ok(own.map_or((on, marked), |k| (gx_prog::spell::On::Counter(k), false)))
}

/// The `this` bits of the placement `ev`: those of a marked row ([`this_bits`]), or for an
/// `On::Counter` row only the mark of one that hears each counter.
pub(super) fn put_bits(ev: &TriggerEvent, grouped: bool, nth: Option<u8>, st: &Subtypes) -> u8 {
    let each = matches!(ev, TriggerEvent::EachCounterPut { .. });
    if own_row(ev, grouped, st).is_some() {
        return u8::from(each) * EACH;
    }
    let minus = matches!(
        ev,
        TriggerEvent::CountersPut {
            counter: Some(Counter::MinusOne),
            ..
        } | TriggerEvent::EachCounterPut {
            counter: Counter::MinusOne,
            ..
        }
    );
    let counter = if minus {
        Counter::MinusOne
    } else {
        Counter::PlusOne
    };
    this_bits(counter, each, nth)
}

/// The `this` marker bits of a counters row: the event, the counter kind, the
/// once-each-turn mark (CR 603.2h, 122.1a) and with `each` the mark that hears
/// every counter (CR 603.2c).
pub(super) fn this_bits(counter: Counter, each: bool, nth: Option<u8>) -> u8 {
    let mut this = THIS;
    if counter == Counter::MinusOne {
        this |= MINUS;
    }
    if nth.is_some() {
        this |= ONCE;
    }
    if each {
        this |= EACH;
    }
    this
}

/// The `this` marker bits of a last-removal row: the event and the once mark.
pub(super) fn last_bits(nth: Option<u8>) -> u8 {
    THIS | LAST | if nth.is_some() { ONCE } else { 0 }
}

/// The `this` bits of a removal row (CR 603.2, 122.6): `THIS | LAST` and a
/// mode code from 1 to 7, `1 + 2 * kind + each` for the kinds time, +1/+1,
/// loyalty and (one or more only) any kind; each counter is an occurrence
/// with `each` (CR 603.2c). Any other kind refuses.
pub(super) fn removal_bits(
    counter: Option<Counter>,
    each: bool,
    nth: Option<u8>,
) -> Result<u8, Refusal> {
    let kind = match counter {
        Some(Counter::Time) => 0,
        Some(Counter::PlusOne) => 1,
        Some(Counter::Loyalty) => 2,
        None if !each => 3,
        _ => return Err("engine:counters removed kind".into()),
    };
    let code = 1 + 2 * kind + u8::from(each);
    let mode = MODE
        .iter()
        .enumerate()
        .filter(|(i, _)| code >> i & 1 != 0)
        .fold(0, |m, (_, b)| m | b);
    Ok(last_bits(nth) | mode)
}

/// The event, seat and subject of a counters row `ev` (CR 603.2, 122.6): an `On::Counter` row
/// ([`own_row`]), or an inert `On::Enter` row its marker bits name. The count of the Nth counter is
/// the row's condition (`nth::counter`). A removal is [`removed_parts`]'s.
pub(super) fn parts<'a>(
    ev: &'a TriggerEvent,
    batch: bool,
    st: &Subtypes,
) -> Result<(gx_prog::spell::On, u8, &'a gx_ir::filter::Filter), Refusal> {
    use gx_prog::spell::{On, seat};
    let (by, objects) = match ev {
        TriggerEvent::CountersPut { objects, by, .. }
        | TriggerEvent::EachCounterPut { objects, by, .. } => (by.as_ref(), objects),
        TriggerEvent::NthCounterPut { objects, .. } => (None, objects),
        _ => return removed_parts(ev),
    };
    let on = own_row(ev, batch, st)
        .transpose()?
        .map_or(On::Enter, On::Counter);
    let by = by.map(super::parts::seat_of).transpose()?;
    Ok((on, by.unwrap_or(seat::ANY), objects))
}

/// The carrier, seat and subject of a removal row `ev` (CR 603.2): the
/// last-removal row (CR 122.1, 702.63a), of time counters only, whose
/// `LAST` mark is the removal of the last one; or a removal row whose `by`
/// is the seat the removal row names (CR 122.6), where only "you" compiles,
/// since a removal no player made passes no other relation's test.
fn removed_parts(
    ev: &TriggerEvent,
) -> Result<(gx_prog::spell::On, u8, &gx_ir::filter::Filter), Refusal> {
    use gx_prog::spell::seat;
    let at = |s, objects| Ok((gx_prog::spell::On::Enter, s, objects));
    let (objects, counter, by, each) = match ev {
        TriggerEvent::LastCounterRemoved { objects, counter } => {
            if *counter != Counter::Time {
                return Err("engine:last counter kind".into());
            }
            return at(seat::ANY, objects);
        }
        TriggerEvent::CountersRemoved {
            objects,
            counter,
            by,
            each,
        } => (objects, counter, by, each),
        _ => return Err("engine:counters removed".into()),
    };
    removal_bits(*counter, *each, None)?;
    match by.as_ref().map(super::parts::seat_of).transpose()? {
        None => at(seat::ANY, objects),
        Some(seat::YOU) => at(seat::YOU, objects),
        Some(_) => Err("engine:counters removed by".into()),
    }
}
