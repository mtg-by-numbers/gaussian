//! `gx-core::control::cast::delve::after`: cards that delve exiles after the other parts of the cost are paid
//! (CR 601.2h, 702.66a).
//!
//! A cost is paid in any order, so a card that is discarded or sacrificed for one part of it can then be exiled for
//! delve. In the mana window that card is not in the graveyard yet. So where another part puts a card there, the window
//! may be left with generic mana unpaid ([`owed`]). The pool pays the rest, and what is left is one more part of the
//! cast's own cost, the last ([`leg`]): so many cards of the graveyard are exiled. That is for a spell's own delve: one
//! that a permanent gives it can end with the other parts, so there every card is exiled in the window.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h).

use gx_prog::filter::Filter;
use gx_prog::part::To;
use gx_prog::spell::Leg;
use gx_prog::spell_legs;

use super::super::costs::{self, OWN};
use super::super::{obj, stage};
use super::*;
use crate::control::activate;
use crate::control::combat::SlotSet;
use crate::control::resolve::splice;
use crate::mana;

/// Whether the part `l` puts what it takes into its owner's graveyard.
pub(in crate::control::cast) fn feeds(l: &Leg) -> bool {
    matches!(l.part().to, To::Discarded | To::Sacrificed)
}

/// Leaves in `set` only what goes to the graveyard of `seat` when it is given up ([`activate::falls`]).
pub(in crate::control::cast) fn keep_cards<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    set: &mut SlotSet,
) -> Result<(), StepError> {
    let moves = activate::zone_moves_replaced(cx)?;
    for (i, w) in set.iter_mut().enumerate() {
        let mut left = *w;
        while left != 0 {
            let b = left.trailing_zeros();
            left &= left - 1;
            if !activate::falls(cx, (seat, (i * 32) as u16 + b as u16), moves) {
                *w &= !(1 << b);
            }
        }
    }
    Ok(())
}

/// The generic mana that the pool of `seat` does not pay for the cast in frame `f` and cards exiled for delve do
/// after the other parts, as little as can be; `None` where the pool pays it all, or no such payment is surely there.
#[cold]
#[inline(never)]
pub(in crate::control) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Option<u16>, StepError> {
    if own_face(cx, f).is_none() {
        return Ok(None);
    }
    let o = obj(cx, f);
    let legs = costs::own_legs(cx, f, o);
    let own = legs.iter().flatten();
    // A part of a card spliced onto it is paid after the last of its own.
    if own.clone().count() >= OWN || !own.clone().any(feeds) || splice::count(cx.g, o) != 0 {
        return Ok(None);
    }
    let (t, admit) = (
        cx.read_plan(f.at as usize),
        crate::control::admit::admit(cx, f)?,
    );
    let cells = mana::pool(cx.g, seat);
    let pays = |n: &u16| {
        let mut less = t;
        less.generic -= n;
        mana::plan(&cells, &less, admit).is_some()
    };
    let least = (0..=t.generic).find(pays).filter(|&n| n != 0);
    let sure = least.is_some() && question::packed::window::payable(cx, f) == Some(true);
    Ok(least.filter(|_| sure))
}

/// The part of the cost of the cast in frame `f` that delve still owes at stage `COSTS`: the mana is paid then, and
/// its plan holds no other generic mana ([`settle`]).
pub(in crate::control::cast) fn leg<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Leg> {
    if f.pc != stage::COSTS || own_face(cx, f).is_none() {
        return None;
    }
    let n = cx.read_plan(f.at as usize).generic;
    (n != 0).then_some(Leg {
        kind: spell_legs::EXILE_FROM_GRAVEYARD,
        n,
        filter: Filter::ANY,
    })
}

/// The mana of the cast in frame `f` is paid, but for `n` generic.
pub(in crate::control::cast) fn settle<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    n: u16,
) -> Result<(), StepError> {
    if own_face(cx, f).is_none() {
        return Ok(());
    }
    let mut t = cx.read_plan(f.at as usize);
    t.generic = n;
    cx.write_plan(f.at as usize, t)
}
