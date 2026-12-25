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

use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::activate::SLOT_WORDS;
use super::super::choose::several as list;
use super::super::combat::{SlotSet, members};
use super::super::step;
use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{CURSOR, SEAT, costs, obj};

/// Whether leg `l` moves two objects or more, each of the caster's choice.
fn takes_several(l: &Leg) -> bool {
    let moves = matches!(
        l.kind,
        leg::SACRIFICE
            | leg::DISCARD
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::FORAGE
    );
    moves && l.n > 1
}

/// Opens the pick list of leg `l` over the cast `f` of `o` by `seat`, before the first pick,
/// and says whether it did. The caller has seen that enough objects fit.
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    l: &Leg,
) -> Result<bool, StepError> {
    if !takes_several(l) {
        return Ok(false);
    }
    // CR 701.61a: a graveyard short of the cards leaves the Food, one pick.
    let l = super::forage_leg::offer(cx, (o, seat), *l, 0)?;
    let Some(n) = u8::try_from(l.n).ok().filter(|_| takes_several(&l)) else {
        return Ok(false);
    };
    let mut cands: SlotSet = [0; SLOT_WORDS];
    costs::each(cx, o, seat, &l, |c| {
        if let Some(w) = cands.get_mut(usize::from(c.slot) / 32) {
            *w |= 1 << (c.slot % 32);
        }
        true
    })?;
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
    // CR 400.7j, 608.2h: what the spell reads of an object is read before any moves.
    for si in members(&set, 0) {
        super::paid_cost::record(cx, o, seat, &l, si)?;
    }
    let mut n = 0;
    for si in members(&set, 0) {
        let Some(incarnation) = cx.g.regions().slots.get(si).map(|s| s.incarnation) else {
            continue;
        };
        let c = ObjRef {
            slot: si as u16,
            incarnation,
        };
        let ev = row(cx, &l, c);
        step::stage(cx, n, ev)?;
        n += 1;
    }
    cx.set(usize::from(f.at) + CURSOR, 1, u64::from(l.n))?;
    cx.pop()?;
    let done = list::move_all(cx, f.at, n)?;
    super::cost_link::delve(cx, f.at, n, done)
}

/// The event that pays leg `l` with the picked `obj` (CR 601.2h).
pub(super) fn row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    obj: ObjRef,
) -> Event {
    let (owner, n) = {
        let r = cx.g.regions();
        (
            r.slots.get(usize::from(obj.slot)).map_or(0, |s| s.owner()),
            r.n,
        )
    };
    match l.kind {
        // CR 701.21a, 701.9a: sacrifice or discard moves to owner's graveyard.
        leg::SACRIFICE | leg::DISCARD => {
            let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
            let cause = if l.kind == leg::DISCARD {
                Cause::Discard
            } else {
                Cause::Sacrifice
            };
            Event::zone_move(0, obj.to_u32(), to, cause)
        }
        // CR 118.3, 400.3: bounce permanent or return graveyard card to owner's hand.
        leg::MOVE | spell_legs::RETURN_FROM_GRAVEYARD => {
            let to = pack_dest(zone::hand(usize::from(owner)), Pos::Top);
            Event::zone_move(0, obj.to_u32(), to, Cause::Cost)
        }
        // CR 118.3, 406.2: exile permanent or card from hand or graveyard.
        leg::MOVE_EXILE | spell_legs::EXILE_FROM_HAND | spell_legs::EXILE_FROM_GRAVEYARD => {
            let to = pack_dest(zone::exile(n), Pos::Top);
            Event::zone_move(0, obj.to_u32(), to, Cause::Exile)
        }
        spell_legs::BLIGHT => super::blight_leg::event(l, obj),
        spell_legs::FORAGE => super::forage_leg::event(cx, obj, owner),
        _ => Event::tap(0, obj.to_u32()),
    }
}
