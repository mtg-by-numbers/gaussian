//! `gx-core::control::cast::splice_legs`: the non-mana legs of spliced cards'
//! costs, paid at stage `COSTS` (CR 702.47a, 601.2h, 118.8).
//!
//! A spliced card's record holds its non-mana part as its `alt` leg: a tap of
//! untapped permanents, a sacrifice, a return to hand, an exile of cards from
//! the caster's graveyard. Stage `COSTS` pays one leg per spliced card, in the
//! order the caster chose, by the same picks the other cost legs use
//! (`costs::answer`), after the mana as every other part that is no mana (CR
//! 601.2g). The frame's `part` byte, free from stage `COSTS` on, holds
//! [`PAYING`] and in its low bits the spliced card whose leg is being paid
//! (`i + 1`), or `0` for the cast's own leg.
//!
//! Cost: a cast with no spliced card pays one `spliced` fact read.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#splice-cr-70247-61210).

use gx_prog::spell::Leg;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::resolve::splice::{count, mark};
use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{CURSOR, PART, stage};

/// `part` bit: the legs of a cast with spliced cards are being paid.
const PAYING: u8 = 0x80;
const IDX: u8 = 0x0F;
/// In [`IDX`]'s place: the first of the cast's own two parts is being paid (`costs::own_legs`), after the
/// spliced cards' and before the other.
const OWN: u8 = IDX;

/// Spliced card `i`'s non-mana leg (CR 702.47a).
pub(super) fn leg_of<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    o: ObjRef,
    i: usize,
) -> Option<Leg> {
    let (_, card) = mark(g, o, i)?;
    let l = p
        .casting(card, 0)
        .iter()
        .find(|c| c.splice())
        .map(|c| c.alt)?;
    (l.kind != 0).then_some(l)
}

/// The first spliced card at or after `from` with a leg: `i + 1`, else 0.
fn next_idx<G: EmitStore + ?Sized>(g: &mut G, p: &dyn Program, o: ObjRef, from: usize) -> u8 {
    (from..count(g, o))
        .find(|&i| leg_of(g, p, o, i).is_some())
        .map_or(0, |i| i as u8 + 1)
}

/// Whether some spliced card has a leg (CR 702.47a).
pub(super) fn any<G: EmitStore + ?Sized>(g: &mut G, p: &dyn Program, o: ObjRef) -> bool {
    next_idx(g, p, o, 0) != 0
}

/// Starts paying the legs of a cast with spliced cards, at the first card with
/// one, or with `two` parts of its own; any other cast is untouched.
pub(super) fn enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    two: bool,
) -> Result<(), StepError> {
    if !two && count(cx.g, o) == 0 {
        return Ok(());
    }
    let first = or_own(next_idx(cx.g, cx.env.derive.prog, o, 0), two);
    cx.set(f.at as usize + PART, 1, u64::from(PAYING | first))
}

/// Behind the last spliced card's leg, the first of the cast's own `two`.
const fn or_own(next: u8, two: bool) -> u8 {
    if next == 0 && two { OWN } else { next }
}

/// The spliced card whose leg is being paid (`i + 1`), 0 for the cast's own, [`OWN`] for the first of two.
fn part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    let p = cx.read(f.at as usize + PART, 1) as u8;
    if p & PAYING != 0 { p & IDX } else { 0 }
}

/// The leg stage `COSTS` pays now (CR 601.2h): the current spliced card's, else
/// the cast's own, one after the other (`costs::own_first`).
pub(super) fn current<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    (main, beside): (Option<Leg>, Option<Leg>),
) -> Option<Leg> {
    let own = beside.is_some_and(|l| super::costs::own_first(main.as_ref(), &l));
    match part(cx, f) {
        // Until its parts are paid, the cast's own cost is what its face asks for.
        0 if beside.is_none() || cx.read(f.at as usize + PART, 1) as u8 & PAYING == 0 => main,
        0 if own => beside,
        0 => main,
        OWN if own => main,
        OWN => beside,
        i => leg_of(cx.g, cx.env.derive.prog, o, usize::from(i) - 1),
    }
}

/// Whether another leg is paid after the one being paid.
pub(super) fn is_part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    part(cx, f) != 0
}

/// A spliced card's leg is paid: moves to the next card's leg, else to the
/// cast's own (CR 601.2h). Stays in stage `COSTS`.
pub(super) fn advance<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    two: bool,
) -> Result<Flow, StepError> {
    let i = part(cx, f);
    if i == 0 {
        return Err(StepError::BadFrame(f.at));
    }
    let next = match i {
        OWN => 0,
        _ => or_own(next_idx(cx.g, cx.env.derive.prog, o, usize::from(i)), two),
    };
    cx.set(f.at as usize + PART, 1, u64::from(PAYING | next))?;
    cx.set(f.at as usize + CURSOR, 1, 0)?;
    cx.set_pc(f.at, stage::COSTS).map(|()| Flow::Continue)
}
