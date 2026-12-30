//! `gx-core::control::cast::several`: a cost part of a cast that moves two objects or more
//! (CR 601.2b, 601.2h, 118.3): they are picked in one list ([`list`]) and move as one batch
//! (CR 603.2c, 603.10a, D4).
//!
//! A part that taps is left as it was, a permanent at a time. So is a payment saved between
//! two picks by an engine that moved each object at its pick: [`open`] takes a part from its
//! first pick only.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Several objects of
//! one cost part".
//!
//! Cost: a part that takes one object pays one compare.

use gx_prog::spell::Leg;
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::activate::costs::event::{self, By};
use super::super::activate::costs::evidence;
use super::super::activate::costs::random;
use super::super::activate::costs::several::{by_total, stop_at_total, takes_several};
use super::super::choose::several as list;
use super::super::combat::{SlotSet, members};
use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{CURSOR, SEAT, costs, obj};

/// Opens the pick list of leg `l` over the cast `f` of `o` by `seat`, before the first pick,
/// and says whether it did. The caller has seen that enough objects fit.
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    l: &Leg,
) -> Result<bool, StepError> {
    if !takes_several(l) {
        if !by_total(l) {
            return Ok(false);
        }
        // CR 701.59a: any number of cards, until their total pays the part.
        let cands = costs::fitting(cx, (o, seat), l)?;
        return list::open(cx, (f.at, seat), &cands, None).map(|()| true);
    }
    // CR 701.61a: a graveyard short of the cards leaves the Food, one pick.
    let l = super::forage_leg::offer(cx, (o, seat), *l, 0)?;
    let Some(n) = u8::try_from(l.n).ok().filter(|_| takes_several(&l)) else {
        return Ok(false);
    };
    let cands = costs::fitting(cx, (o, seat), &l)?;
    list::open(cx, (f.at, seat), &cands, Some(n)).map(|()| true)
}

/// After pick `si` of the list at `at`, for the cast `f`.
pub(in crate::control) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, f): (usize, FrameRef),
    si: usize,
) -> Result<(), StepError> {
    let o = obj(cx, f);
    match costs::cost_leg(cx, f, o) {
        Some(l) if l.kind == spell_legs::FORAGE => {
            list::forage(cx, at, si, super::forage_leg::mixes())
        }
        Some(l) if by_total(&l) => stop_at_total(cx, at, &l),
        _ => Ok(()),
    }
}

/// Pays with what the finished list `picks` holds: every pick is counted, the list pops, and
/// the objects move as one batch.
pub(in crate::control) fn deliver<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    picks: FrameRef,
    f: FrameRef,
) -> Result<(), StepError> {
    let seat = cx.read(usize::from(f.at) + SEAT, 1) as u8;
    let o = obj(cx, f);
    let l = costs::cost_leg(cx, f, o).ok_or(StepError::BadFrame(f.at))?;
    let set = list::picked(cx, usize::from(picks.at));
    cx.pop()?;
    give(cx, f, (o, seat), &l, &set)
}

/// Pays part `l` of the cost of the cast `f` of `o` with cards no one picks (CR 701.9b); false where there
/// are too few.
pub(super) fn at_random<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    l: &Leg,
) -> Result<bool, StepError> {
    let fits = costs::fitting(cx, (o, seat), l)?;
    match random::draw(cx, seat, fits, l.n)? {
        Some(set) => give(cx, f, (o, seat), l, &set).map(|()| true),
        None => Ok(false),
    }
}

/// Pays part `l` of the cost of the cast `f` of `o` with the objects of `set`, one batch.
fn give<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    l: &Leg,
    set: &SlotSet,
) -> Result<(), StepError> {
    // CR 400.7j, 608.2h: what the spell reads of an object is read before any moves.
    for si in members(set, 0) {
        super::paid_cost::record(cx, o, seat, l, si)?;
    }
    let mut n = 0;
    for si in members(set, 0) {
        n = event::stage(cx, n, (l.kind, l.n), si, by(o, seat))?;
    }
    cx.set(usize::from(f.at) + CURSOR, 1, u64::from(l.n))?;
    // CR 701.59a: evidence collected for a spell is collected as any is.
    let rows = match l.kind {
        spell_legs::COLLECT_EVIDENCE => evidence::collected(cx, n, seat)?,
        _ => n,
    };
    let done = list::move_all(cx, f.at, rows)?;
    super::cost_link::delve(cx, f.at, n, done)
}

/// Who pays for the spell `o`.
pub(super) fn by(o: ObjRef, seat: u8) -> By {
    By {
        seat,
        src: o.to_u32(),
        cycling: false,
    }
}
