//! `gx-core::control::cast::splice_legs`: the non-mana legs of spliced cards'
//! costs, paid at stage `COSTS` (CR 702.47a, 601.2h, 118.8).
//!
//! A spliced card's record holds its non-mana part as its `alt` leg: a tap of
//! untapped permanents, a sacrifice, a return to hand, an exile of cards from
//! the caster's graveyard. Stage `COSTS` pays one leg per spliced card, in the
//! order the caster chose, by the same picks the other cost legs use
//! (`costs::answer`), after the mana as every other part that is no mana (CR
//! 601.2g), and then the parts of the cast's own cost (`costs::own_legs`). Where
//! there is more than one, the frame's `part` byte, free from stage `COSTS` on,
//! holds [`PAYING`] and in its low bits the place of the part being paid.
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
use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::costs::{self, Legs};
use super::{CURSOR, PART, stage};
use crate::marks::link;

/// `part` bit: the parts of a cast with more than one are being paid.
const PAYING: u8 = 0x80;
/// Which one, counted from 1: the spliced cards', then the cast's own ([`costs::own_legs`]).
const IDX: u8 = 0x0F;
/// The first of the cast's own.
const OWN: u8 = (link::SPLICE.1 - link::SPLICE.0) as u8 + 2;
const _: () = assert!(OWN as usize + costs::OWN - 1 <= IDX as usize);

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

/// The part in place `i`.
fn at<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    (o, legs): (ObjRef, &Legs),
    i: u8,
) -> Option<Leg> {
    match i.checked_sub(OWN) {
        Some(k) => legs.get(usize::from(k)).copied().flatten(),
        None => leg_of(g, p, o, usize::from(i.checked_sub(1)?)),
    }
}

/// The first place from `i` on that has a part.
fn from<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    (o, legs): (ObjRef, &Legs),
    i: u8,
) -> Option<u8> {
    (i..OWN + legs.len() as u8).find(|&i| at(g, p, (o, legs), i).is_some())
}

/// Whether some spliced card has a leg (CR 702.47a).
pub(super) fn any<G: EmitStore + ?Sized>(g: &mut G, p: &dyn Program, o: ObjRef) -> bool {
    (0..count(g, o)).any(|i| leg_of(g, p, o, i).is_some())
}

/// Starts paying the parts of a cast that has more than one, at the first, `legs` its own; any other cast is
/// untouched.
pub(super) fn enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    legs: &Legs,
) -> Result<(), StepError> {
    if count(cx.g, o) == 0 && legs.iter().flatten().count() < 2 {
        return Ok(());
    }
    match from(cx.g, cx.env.derive.prog, (o, legs), 1) {
        Some(i) => cx.set(f.at as usize + PART, 1, u64::from(PAYING | i)),
        None => Ok(()),
    }
}

/// The place of the part being paid; `None` for the only one.
fn part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    let p = cx.read(f.at as usize + PART, 1) as u8;
    (p & PAYING != 0).then_some(p & IDX)
}

/// The part stage `COSTS` pays now, `legs` the cast's own (CR 601.2h).
pub(super) fn current<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    legs: &Legs,
) -> Option<Leg> {
    match part(cx, f) {
        Some(i) => at(cx.g, cx.env.derive.prog, (o, legs), i),
        None => legs.iter().flatten().next().copied(),
    }
}

/// The parts paid after the one being paid now.
pub(super) fn later<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    legs: &Legs,
) -> impl Iterator<Item = Leg> + use<J, L, G, C> {
    let now = part(cx, f).unwrap_or(IDX);
    let mut out = [None; IDX as usize];
    for (i, to) in out.iter_mut().enumerate().skip(now.into()) {
        *to = at(cx.g, cx.env.derive.prog, (o, legs), i as u8 + 1);
    }
    out.into_iter().flatten()
}

/// A part is paid: moves to the next, and says whether there is one (CR 601.2h). Stays in stage `COSTS`.
pub(super) fn advance<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    legs: &Legs,
) -> Result<bool, StepError> {
    let Some(i) = part(cx, f) else {
        return Ok(false);
    };
    let Some(next) = from(cx.g, cx.env.derive.prog, (o, legs), i + 1) else {
        return Ok(false);
    };
    cx.set(f.at as usize + PART, 1, u64::from(PAYING | next))?;
    cx.set(f.at as usize + CURSOR, 1, 0)?;
    cx.set_pc(f.at, stage::COSTS).map(|()| true)
}
