//! `gx-core::control::question::choice`: whether a play can still be paid for once a choice that is
//! made while it is announced is in its cost: a target that adds to it, X, a mode, an extra cost, or
//! how a symbol is paid (CR 601.2b, 601.2c, 601.2f, 601.2h, 107.4e, 107.4f).
//!
//! The caller works out what the play costs with the choice; the packed search ([`packed`]) says
//! whether that can be paid. A new kind of cost needs nothing here.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::super::activate::Met;
use super::packed::loss::Terms;
use super::packed::{Of, Price, steps};
use super::*;
use crate::payment::search::Answer as Found;
use gx_prog::spell::FlexPip;

/// How the names of the judge's wrong engines begin.
const JUDGE: [&str; 3] = ["judge-", "announced-judge-", "listing-judge-"];

/// The most ways to pay the symbols of one cost that are asked about.
const WAYS: u32 = 32;

/// Engine point (wrong): every way to pay a symbol is offered.
pub(in crate::control) fn unfiltered() -> bool {
    gx_state::mutant::on("cast-flex-option-unfiltered")
}

/// Whether `seat` can pay for `of` at the price `at`. `None` where the search has no answer: the
/// caller's own then stands.
#[cold]
#[inline(never)]
pub(in crate::control) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    of: Of,
    at: Price,
) -> Option<bool> {
    // A wrong engine of the walk is tested by the walk, one of the judge by the judge.
    let walk = ask::stands_down() || twice::count_alone() || unfiltered();
    if walk || JUDGE.iter().any(|g| gx_state::mutant::in_group(g)) {
        return None;
    }
    let terms = Terms {
        price: Some(at),
        ..Terms::ANY
    };
    let (said, _) = steps::ask_as(cx, seat, of, terms).ok()?;
    match said.told.answer {
        Found::Yes => Some(true),
        Found::No => Some(false),
        Found::Limit(_) => None,
    }
}

/// Whether the count of the mana says for sure what the cast in frame `f` can pay: `met` is a walk over
/// plain sources alone, nothing helps to pay, and the cost takes nothing else.
pub(in crate::control) fn counted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    met: &Met,
) -> Result<bool, StepError> {
    if !met.is_plain() || cast::convoke::tap_pay_face(cx, f)?.is_some() {
        return Ok(false);
    }
    let o = cast::obj(cx, f);
    let legs = cast::costs::own_legs(cx, f, o);
    Ok(legs.iter().all(Option::is_none))
}

/// Whether `pays` holds for one of the ways to pay `symbols`: it gets the mana and the life they add
/// (CR 107.4e, 107.4f, 601.2b). `None`: for none of them surely, and one is not known.
pub(in crate::control) fn some_way(
    symbols: &[FlexPip],
    pays: &mut impl FnMut(&Pips, u16) -> Option<bool>,
) -> Option<bool> {
    let ways = symbols
        .iter()
        .fold(1u32, |n, p| n.saturating_mul(p.options().into()));
    if ways > WAYS {
        return None;
    }
    let mut known = true;
    for nth in 0..ways as usize {
        let of = twice::choices(symbols, nth);
        let (mut more, mut life) = ([0; 8], 0);
        for (i, p) in symbols.iter().enumerate() {
            p.apply((of >> (2 * i) & 3) as u8, &mut more, &mut life);
        }
        match pays(&more, life) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => known = false,
        }
    }
    known.then_some(false)
}
