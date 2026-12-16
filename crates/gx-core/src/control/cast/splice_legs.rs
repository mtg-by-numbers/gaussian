//! `gx-core::control::cast::splice_legs`: the non-mana legs of spliced cards'
//! costs, paid at stage `COSTS` (CR 702.47a, 601.2h, 118.8).
//!
//! A spliced card's record holds its non-mana part as its `alt` leg: a tap of
//! untapped permanents, a sacrifice, a return to hand, an exile of cards from
//! the caster's graveyard. Stage `COSTS` pays one leg per spliced card, in the
//! order the caster chose, by the same picks the other cost legs use
//! (`costs::answer`). Taps are paid before the mana window and every other leg
//! after it, as an alternative or additional cost's are; the frame's `part`
//! byte, free from stage `COSTS` on, holds the phase ([`PRE`] or [`POST`]) and
//! in its low bits the spliced card whose leg is being paid (`i + 1`), or `0`
//! for the cast's own leg ([`filter`] keeps only that phase's).
//!
//! Cost: a cast with no spliced card pays one `spliced` fact read.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#splice-cr-70247-61210).

use gx_prog::spell::{Leg, leg};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::resolve::splice::{count, mark};
use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{CURSOR, PART, stage};

/// `part` bit: the taps before the mana window are being paid.
const PRE: u8 = 0x40;
/// `part` bit: the legs after the mana window are being paid.
const POST: u8 = 0x80;
const IDX: u8 = 0x0F;

/// Spliced card `i`'s non-mana leg when it belongs to the phase (taps before
/// the mana window, every other leg after it).
fn leg_of<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    o: ObjRef,
    i: usize,
    pre: bool,
) -> Option<Leg> {
    let (_, card) = mark(g, o, i)?;
    let l = p
        .casting(card, 0)
        .iter()
        .find(|c| c.splice())
        .map(|c| c.alt)?;
    (l.kind != 0 && (l.kind == leg::TAP_UNTAPPED) == pre).then_some(l)
}

/// The first spliced card at or after `from` with a leg in the phase: `i + 1`.
fn next_idx<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    o: ObjRef,
    from: usize,
    pre: bool,
) -> u8 {
    (from..count(g, o))
        .find(|&i| leg_of(g, p, o, i, pre).is_some())
        .map_or(0, |i| i as u8 + 1)
}

/// Whether some spliced card has a leg in the phase (CR 702.47a).
pub(super) fn any<G: EmitStore + ?Sized>(g: &mut G, p: &dyn Program, o: ObjRef, pre: bool) -> bool {
    next_idx(g, p, o, 0, pre) != 0
}

/// Starts the phase (`pre`: before the mana window) of a cast with spliced
/// cards, at the first card with a leg in it; a cast with none is untouched.
pub(super) fn enter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    pre: bool,
) -> Result<(), StepError> {
    if count(cx.g, o) == 0 {
        return Ok(());
    }
    let first = next_idx(cx.g, cx.env.derive.prog, o, 0, pre);
    cx.set(
        f.at as usize + PART,
        1,
        u64::from(if pre { PRE } else { POST } | first),
    )
}

fn phase<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(bool, u8)> {
    let p = cx.read(f.at as usize + PART, 1) as u8;
    (p & (PRE | POST) != 0).then_some((p & PRE != 0, p & IDX))
}

/// The cost stage's next stage when no leg is left to pay: the phase's, else
/// `legacy`.
pub(super) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    legacy: u16,
) -> u16 {
    match phase(cx, f) {
        Some((true, _)) => stage::MANA,
        Some((false, _)) => stage::COMMIT,
        None => legacy,
    }
}

/// The leg stage `COSTS` pays now (CR 601.2h): the current spliced card's, else
/// the cast's own `main` leg, kept only when it belongs to the phase (a tap is
/// paid before the mana window, any other leg after it).
pub(super) fn current<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    main: Option<Leg>,
) -> Option<Leg> {
    let Some((pre, i)) = phase(cx, f) else {
        return main;
    };
    if i == 0 {
        return main.filter(|l| (l.kind == leg::TAP_UNTAPPED) == pre);
    }
    leg_of(cx.g, cx.env.derive.prog, o, usize::from(i) - 1, pre)
}

/// Whether the leg being paid is a spliced card's.
pub(super) fn is_part<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    phase(cx, f).is_some_and(|(_, i)| i != 0)
}

/// A spliced card's leg is paid: moves to the next card's leg of the phase, else
/// to the cast's own (CR 601.2h). Stays in stage `COSTS`.
pub(super) fn advance<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<Flow, StepError> {
    let Some((pre, i)) = phase(cx, f) else {
        return Err(StepError::BadFrame(f.at));
    };
    let next = next_idx(cx.g, cx.env.derive.prog, o, usize::from(i), pre);
    cx.set(
        f.at as usize + PART,
        1,
        u64::from(if pre { PRE } else { POST } | next),
    )?;
    cx.set(f.at as usize + CURSOR, 1, 0)?;
    cx.set_pc(f.at, stage::COSTS).map(|()| Flow::Continue)
}
