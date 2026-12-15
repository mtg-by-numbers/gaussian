//! `gx-core::control::activate::costs::evidence`: collect evidence as a cost leg
//! (CR 701.59a, 701.59b): exile any number of cards from the activator's graveyard whose
//! total mana value is the leg's `n` or more.
//!
//! Paid as [`super::tap`]'s power leg is: one `Choose` pick at a time, each card exiled at
//! once through `act` (CR 601.2h), the running total of mana values in the cost plan's `x`
//! word ([`tap::TOTAL_AT`]), and `DONE` offered once it reaches `n`. The leg is offered only
//! while the graveyard's cards total `n` (CR 701.59b: a player who cannot exile that much
//! cannot choose to collect evidence).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::Leg;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Buffer;

use super::super::super::combat::members;
use super::super::super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError};
use super::{Paid, SLOT_BASE, Who, fit_set, moved, tap};
use crate::legal::{Sink, class, code};

/// Whether leg kind `k` is the collect evidence leg.
pub(super) const fn is(k: u8) -> bool {
    k == gx_prog::spell_legs::COLLECT_EVIDENCE
}

/// The mana value of the card in `si` (CR 202.3), 0 for none.
fn value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
    let mut have = 0i64;
    for si in members(&set, 0) {
        have += value(cx, si);
    }
    have >= i64::from(l.n)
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
    l: &Leg,
    (part, nx): (u8, u8),
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    if part >> 4 == 0 {
        cx.set(at + super::PART, 1, u64::from((part & 15) | 0x10))?;
        cx.set(at + tap::TOTAL_AT, 2, 0)?;
    }
    let set = fit_set(cx, l, w);
    if members(&set, 0).next().is_none() {
        if !reached(cx, f, l) {
            return Ok(Paid::Fail);
        }
        cx.set(at + super::PART, 1, u64::from(nx))?;
        return Ok(Paid::On(Flow::Continue));
    }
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
    l: &Leg,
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
    let inc = cx.g.regions().slots.get(si).map_or(0, |s| s.incarnation);
    let o = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    moved::pay(cx, f, o, true)
}
