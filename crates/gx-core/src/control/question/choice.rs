//! `gx-core::control::question::choice`: whether a play can still be paid for once a choice that is
//! made while it is announced is in its cost: a target that adds to it, X, a mode, an extra cost, or
//! how a symbol is paid (CR 601.2b, 601.2c, 601.2f, 601.2h, 107.4e, 107.4f).
//!
//! The caller works out what the play costs with the choice; the packed search ([`packed`]) says
//! whether that can be paid. A new kind of cost needs nothing here.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::packed::{Of, Price, steps};
use super::*;
use crate::payment::search::Answer as Found;

/// How the names of the judge's wrong engines begin.
const JUDGE: [&str; 3] = ["judge-", "announced-judge-", "listing-judge-"];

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
    if ask::stands_down() || JUDGE.iter().any(|g| gx_state::mutant::in_group(g)) {
        return None;
    }
    let (said, _) = steps::ask_at(cx, seat, of, Some(at)).ok()?;
    match said.told.answer {
        Found::Yes => Some(true),
        Found::No => Some(false),
        Found::Limit(_) => None,
    }
}
