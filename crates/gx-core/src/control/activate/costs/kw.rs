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
//! Cost: one walk of the battlefield and one of the graveyard per payable test.

use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::sba_cand::counter::MINUS_ONE;

use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{PART, SLOT_BASE, Who, each, each_unordered, emit, moved};
use crate::legal::{Sink, class, code};

/// How many objects leg `l` picks: one creature for a blight of any count.
pub(super) fn picks(l: &Leg) -> u16 {
    // Mutant: a blight is payable with no creature to take the counters (CR 701.68b).
    if l.kind == spell_legs::BLIGHT && gx_state::mutant::on("blight-no-creature-needed") {
        0
    } else if l.kind == spell_legs::BLIGHT {
        1
    } else {
        l.n
    }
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
fn mixes() -> bool {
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
