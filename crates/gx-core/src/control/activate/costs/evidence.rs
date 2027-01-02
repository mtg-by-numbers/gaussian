//! `gx-core::control::activate::costs::evidence`: collect evidence as a cost leg
//! (CR 701.59a, 701.59b): exile any number of cards from the activator's graveyard whose
//! total mana value is the leg's `n` or more.
//!
//! The cards are picked in one list ([`several`]), which offers `DONE` once their mana values
//! total `n`, and leave in one batch (CR 601.2h, 603.2c). [`list`], [`pick`] and [`stop`] finish
//! a payment saved by an engine that exiled each card at its pick, the running total in the
//! cost plan's `x` word ([`tap::TOTAL_AT`]). The leg is offered only
//! while the graveyard's cards total `n` (CR 701.59b: a player who cannot exile that much
//! cannot choose to collect evidence).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::event::emit::act_kind;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer;

use super::super::super::choose::several;
use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use super::{Paid, SLOT_BASE, Who, event, fit_set, tap};
use crate::legal::{Sink, class, code};

/// The mana value of the card in `si` (CR 202.3), 0 for none.
pub(super) fn value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> i64 {
    // Engine point (CR 701.59a): each card counts one, not its mana value.
    if gx_state::mutant::on("evidence-counts-cards") {
        return 1;
    }
    gx_view::chars::get(&cx.d.view(), si).map_or(0, |e| i64::from(e.mana_value))
}

/// Whether the graveyard's cards total `l.n` or more (CR 701.59b). Every caller has
/// pulled `chars`.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    w: Who,
) -> bool {
    let set = fit_set(cx, l, w);
    enough(cx, &set, l)
}

/// Whether the cards in `set` total `l.n` or more (CR 701.59a, 701.59b), for an ability and for a
/// spell. Expects `chars` pulled.
pub(in crate::control) fn enough<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
    l: &Leg,
) -> bool {
    total(cx, set) >= i64::from(l.n)
}

/// Whether the cards in `set` can pay two parts of one cost, of which the first still asks for a total of `n` and the
/// second for `later` (CR 118.3, 701.59a): some of them total `n` or more and leave `later` or more. Expects
/// `chars` pulled.
pub(in crate::control) fn both<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
    (n, later): (i64, i64),
) -> bool {
    let most = total(cx, set) - later;
    // A bit for each total that some of them have. No part asks for more than fits.
    let sums = members(set, 0).fold(1u128, |sums, si| {
        let v = u32::try_from(value(cx, si)).unwrap_or(0);
        sums | sums.checked_shl(v).unwrap_or(0)
    });
    (n.max(0)..=most.min(127)).any(|t| sums >> t & 1 != 0)
}

/// Stages after the `n` rows of a finished payment of a part what was done by it ([`deed`]), and returns how many rows
/// there are then. Every payment ends here, an ability's or a spell's cost and an instruction alike, so the act is of
/// the batch that takes the cards.
pub(in crate::control) fn collected<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    by: (u8, u8),
) -> Result<usize, StepError> {
    let Some(act) = deed(cx, by) else {
        return Ok(n);
    };
    super::super::super::step::stage(cx, n, act)?;
    Ok(n + 1)
}

/// The act of `seat` who pays a part of kind `part` in full: they collected evidence or foraged (CR 701.59a, 701.61a).
/// `None` for any other part, and where no trigger hears it.
pub(in crate::control) fn deed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (part, seat): (u8, u8),
) -> Option<gx_state::event::Event> {
    // Engine points (CR 701.59a, 701.61a): wrong, no trigger hears that a player did it.
    let (did, unheard) = match part {
        spell_legs::COLLECT_EVIDENCE => (
            act_kind::COLLECTED_EVIDENCE,
            gx_state::mutant::on("evidence-collected-unheard"),
        ),
        spell_legs::FORAGE => (act_kind::FORAGED, gx_state::mutant::on("forage-unheard")),
        _ => return None,
    };
    if unheard || !crate::act::acts_on::heard(cx.env.derive.prog) {
        return None;
    }
    Some(crate::act::acts_on::event(did, seat, (0, 0)))
}

/// The total mana value of the cards in `set`. Expects `chars` pulled.
pub(in crate::control) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
) -> i64 {
    members(set, 0).map(|si| value(cx, si)).sum()
}

/// Whether the total exiled so far reaches `n`.
fn reached<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
) -> bool {
    i64::from(tap::total(cx, f)) >= i64::from(l.n)
}

/// The cost stage's arm: it ends on `DONE` or when no card is left, and only with the total
/// reached.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    w: Who,
    (ab, l): (&Ability<'_>, &Leg),
    (part, nx): (u8, u8),
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    let first = part >> 4 == 0;
    let set = fit_set(cx, l, w);
    if members(&set, 0).next().is_none() {
        let done = if first { l.n == 0 } else { reached(cx, f, l) };
        if !done {
            return Ok(Paid::Fail);
        }
        // CR 701.59a: evidence 0 is collected with no card at all.
        // Engine point (CR 701.59a): wrong, no trigger hears of that.
        if first && !gx_state::mutant::on("evidence-of-no-card-unheard") {
            super::several::pay(cx, f, ab, None)?;
            return Ok(Paid::On(Flow::Continue));
        }
        cx.set(at + super::PART, 1, u64::from(nx))?;
        return Ok(Paid::On(Flow::Continue));
    }
    if first {
        // CR 603.2c: the cards are picked first and leave together.
        several::open(cx, (f.at, w.0), &set, None)?;
        if l.n == 0
            && let Some(list) = cx.top()
        {
            super::several::stop_at_total(cx, usize::from(list.at), l)?;
        }
        return Ok(Paid::On(Flow::Continue));
    }
    // A payment saved after a card had left goes on a card at a time.
    Ok(Paid::On(Flow::Decide(Ask {
        seat: w.0,
        answerer: w.0,
        kind: DecisionKind::Choose,
    })))
}

/// The decision list: each card left, `CHOOSE | slot + 16`, then `DONE` once the total
/// reaches `n`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    w: Who,
    sink: &mut Sink,
) {
    let set = fit_set(cx, l, w);
    for si in members(&set, 0) {
        if !sink.push(code(class::CHOOSE, si as u32 + SLOT_BASE)) {
            return;
        }
    }
    if reached(cx, f, l) {
        sink.push(code(class::DONE, 0));
    }
}

/// Answers `DONE`: the leg is paid.
pub(super) fn stop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
    part: u8,
) -> Result<(), StepError> {
    let nx = (part & 15) + 1;
    if !reached(cx, f, l) || usize::from(nx) > super::NIBBLE {
        return Err(StepError::OutOfRange);
    }
    cx.set(f.at as usize + super::PART, 1, u64::from(nx))
}

/// Exiles the card in `si` as one pick and adds its mana value to the total.
pub(super) fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (si, w): (usize, Who),
    (ab, l): (&Ability<'_>, &Leg),
) -> Result<(), StepError> {
    let set = fit_set(cx, l, w);
    if set
        .get(si / 32)
        .is_none_or(|word| word & (1 << (si % 32)) == 0)
    {
        return Err(StepError::OutOfRange);
    }
    let t = (i64::from(tap::total(cx, f)) + value(cx, si)).min(i64::from(i16::MAX));
    cx.set(f.at as usize + tap::TOTAL_AT, 2, u64::from(t as u16))?;
    let o = event::object(cx.g, si);
    event::pay(cx, f, (ab, l), o).map(|_| ())
}
