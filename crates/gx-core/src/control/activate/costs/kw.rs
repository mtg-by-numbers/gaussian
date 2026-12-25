//! `gx-core::control::activate::costs::kw`: the blight and forage cost legs
//! (CR 701.68a, 701.61a, 602.2b, 118.3).
//!
//! [`spell_legs::BLIGHT`] takes one creature the activator controls and puts
//! its `n` -1/-1 counters on it, so its `n` is the counters and one pick is
//! all it owes ([`picks`]). [`spell_legs::FORAGE`] exiles `n` (three) cards
//! of the activator's graveyard, a pick each, or sacrifices one permanent
//! passing the filter, a Food, in one pick that ends the leg; once a card is
//! exiled only graveyard cards are offered.
//!
//! [`spell_legs::REMOVE_COUNTERS_FROM`] removes counters from one permanent the
//! activator controls and chooses ([`remove_from`], CR 118.3, 602.2b, 122.8).
//!
//! Cost: one walk of the battlefield and one of the graveyard per payable test.

use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone;
use gx_view::sba_cand::counter::{self, MINUS_ONE};

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{PART, SLOT_BASE, Who, each, each_unordered, emit, moved};
use crate::legal::{Sink, class, code};

/// Whether leg kind `k` is paid by one pick that takes its counters: a blight, or a
/// counter removal from a chosen permanent.
pub(super) const fn pays(k: u8) -> bool {
    matches!(k, spell_legs::BLIGHT | spell_legs::REMOVE_COUNTERS_FROM)
}

/// Whether the counters by which `seat` would pay a leg [`pays`] names, of kind `k` and
/// number `n`, with the object in `si` can't be put or taken (CR 614.17b).
pub(super) fn cant_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (k, n): (u8, u16),
    si: usize,
    seat: u8,
) -> bool {
    if k == spell_legs::BLIGHT {
        let word = u32::from(MINUS_ONE) | u32::from(n) << 8;
        return super::counters::cant(cx, EventKind::AddCounters, (si, seat), word);
    }
    taken(cx, si, n)
        .is_some_and(|word| super::counters::cant(cx, EventKind::RemoveCounters, (si, seat), word))
}

/// The counters a remove-from leg of number `n` takes from the object in `si`, as the
/// event's word: of any kind, the kind with the lowest id it holds.
fn taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    n: u16,
) -> Option<u32> {
    let (amount, mut kind) = super::counters::amount_kind(n);
    if kind == gx_prog::filter::atom::ANY_COUNTER {
        let r = cx.g.regions();
        let s = r.slots.get(si)?;
        kind = (1..=u8::MAX).find(|&k| counter::counters_in(r.counter_spill, s, k) > 0)?;
    }
    Some(u32::from(kind) | u32::from(amount) << 8)
}

/// Pays the pick `o` of a leg [`pays`] names.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    l: &Leg,
) -> Result<(), StepError> {
    if l.kind == spell_legs::BLIGHT {
        blight(cx, f, o, l.n).map(|_| ())
    } else {
        remove_from(cx, f, o, l).map(|_| ())
    }
}

/// How many objects leg `l` picks: one creature for a blight of any count, one
/// permanent for a counter removal of any amount.
pub(super) fn picks(l: &Leg) -> u16 {
    // Mutant: a blight is payable with no creature to take the counters (CR 701.68b).
    if l.kind == spell_legs::BLIGHT && gx_state::mutant::on("blight-no-creature-needed") {
        0
    } else if pays(l.kind) {
        1
    } else {
        l.n
    }
}

/// How many objects leg `l` takes, a count of at least one.
pub(in super::super) fn takes(l: &Leg) -> u16 {
    picks(l).max(1)
}

/// How many more picks leg `l` asks for after `k`: a forage the first time
/// asks for one (a Food ends it, a card goes on).
pub(super) fn need(l: &Leg, k: u16) -> u16 {
    if l.kind == spell_legs::FORAGE && k == 0 {
        1
    } else {
        picks(l) - k
    }
}

/// Refuses a pick `si` of leg `l` that mixes the ways of a forage: a
/// permanent after a card is exiled (CR 701.61a).
pub(super) fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    part: u8,
    si: usize,
) -> Result<(), StepError> {
    if l.kind == spell_legs::FORAGE && part >> 4 > 0 && !mixes() && on_battlefield(cx, si) {
        return Err(StepError::OutOfRange);
    }
    Ok(())
}

/// Wrong engine: a forage mixes its two ways.
pub(super) fn mixes() -> bool {
    gx_state::mutant::on("forage-mixes-ways")
}

/// Whether a forage leg is payable: a Food to sacrifice, or `n` graveyard
/// cards to exile (CR 701.61a). Built from the two legs it stands for.
pub(super) fn forage_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    l: &Leg,
) -> bool {
    let food = Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: l.filter,
    };
    let yard = Leg {
        kind: spell_legs::EXILE_FROM_GRAVEYARD,
        n: l.n,
        filter: gx_prog::filter::Filter::ANY,
    };
    let mut have = 0u16;
    each_unordered(cx, &food, who, |_| {
        have += 1;
        false
    });
    // Mutant: the Food is the only way.
    let mut cards = 0u16;
    each_unordered(cx, &yard, who, |_| {
        cards += 1;
        cards < l.n
    });
    have > 0 || (cards >= l.n && !gx_state::mutant::on("forage-cost-sacrifice-only"))
}

/// Whether the graveyard holds the cards forage leg `l` exiles (CR 701.61a).
pub(super) fn cards_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> bool {
    let yard = Leg {
        kind: spell_legs::EXILE_FROM_GRAVEYARD,
        n: l.n,
        filter: gx_prog::filter::Filter::ANY,
    };
    let mut cards = 0u16;
    each_unordered(cx, &yard, who, |_| {
        cards += 1;
        cards < l.n
    });
    cards >= l.n
}

/// Pays the blight pick `o`: `n` -1/-1 counters on it, one row (CR 701.68a).
pub(super) fn blight<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    n: u16,
) -> Result<bool, StepError> {
    // Mutant: the blight puts no counter.
    if gx_state::mutant::on("blight-cost-no-counters") {
        return Ok(true);
    }
    let word = u32::from(MINUS_ONE) | u32::from(n) << 8;
    emit(
        cx,
        f,
        &Event::new(EventKind::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(word),
    )
}

/// Whether the object in slot `si` is on the battlefield.
pub(super) fn on_battlefield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    let r = cx.g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n))
}

/// Pays a forage pick `o` (CR 701.61a): a graveyard card is exiled and counts
/// as one of the `n`; a permanent is sacrificed and ends the leg.
pub(super) fn forage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    (l, part, picked): (&Leg, u8, u16),
) -> Result<(), StepError> {
    let at = f.at as usize + PART;
    if on_battlefield(cx, usize::from(o.slot)) {
        let done = u64::from((part & 15) | (l.n.min(15) as u8) << 4);
        if moved::sacrifice(cx, f, o)? {
            cx.set(at, 1, done)?;
        }
        return Ok(());
    }
    let k = picked.saturating_add(1).min(15) as u8;
    cx.set(at, 1, u64::from((part & 15) | k << 4))?;
    moved::pay(cx, f, o, true)
}

/// Lists the candidates of forage leg `l` (CR 701.61a): each Food, and each
/// card of the graveyard when it holds enough to exile; only the cards once
/// one is exiled.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    who: Who,
    sink: &mut Sink,
) {
    let started = cx.read(f.at as usize + PART, 1) >> 4 > 0 && !mixes();
    let food = Leg {
        kind: leg::SACRIFICE,
        ..*l
    };
    let bf = super::pick::pool(cx, &food, who.0);
    let mut cards = 0u16;
    let yard = Leg {
        kind: spell_legs::EXILE_FROM_GRAVEYARD,
        n: l.n,
        filter: gx_prog::filter::Filter::ANY,
    };
    each_unordered(cx, &yard, who, |_| {
        cards += 1;
        cards < l.n
    });
    each(cx, l, who, |si| {
        let on_bf = bf
            .get(usize::from(si) / 32)
            .is_some_and(|w| w >> (si % 32) & 1 != 0);
        let skip = if on_bf {
            started
        } else {
            !started && cards < l.n
        };
        skip || sink.push(code(class::CHOOSE, u32::from(si) + SLOT_BASE))
    });
}

/// Whether slot `s` holds the counters leg `l` removes (CR 122.8, 602.2b): the
/// leg's amount of its kind, or of any kind together.
pub(super) fn holds(l: &Leg, pool: &[CounterCell], s: &Slot) -> bool {
    let (amount, kind) = super::counters::amount_kind(l.n);
    // Mutant: a permanent with no counter is offered.
    if gx_state::mutant::on("remove-counters-from-needs-none") {
        return true;
    }
    let held = if kind == gx_prog::filter::atom::ANY_COUNTER {
        counter::counters_total(pool, s)
    } else {
        counter::counters_in(pool, s, kind)
    };
    amount != 0 && kind != 0 && held >= u32::from(amount)
}

/// Pays the pick `o` of a remove-from leg: `n` counters leave it in one row
/// (CR 122.8, 118.3). A leg of any kind takes the kind with the lowest id the
/// permanent holds.
pub(super) fn remove_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    l: &Leg,
) -> Result<bool, StepError> {
    // Mutant: the removal takes no counter.
    if gx_state::mutant::on("remove-counters-from-takes-none") {
        return Ok(true);
    }
    let word = taken(cx, usize::from(o.slot), l.n).ok_or(StepError::OutOfRange)?;
    let ev = Event::new(EventKind::RemoveCounters, 0)
        .with_a(o.to_u32())
        .with_c(word);
    let ev = super::counters::paid_by(cx, f, ev);
    emit(cx, f, &ev)
}
