//! `gx-core::control::activate::costs::several`: a cost part of an activation, or of a
//! payment made as an ability resolves, that moves two objects or more (CR 602.2b, 601.2h,
//! 118.3): they are picked in one list ([`list`]) and move as one batch (CR 603.2c,
//! 603.10a, D4).
//!
//! Left as they were, an object at a time: a part that taps, puts or takes counters, and
//! `spell_legs::PUT_FROM_HAND_TOP`, whose picks are also the order of the cards.
//!
//! A payment saved between two picks by an engine that moved each object at its pick has
//! picks counted in its frame, and goes on that way: [`open`] takes a part from its first
//! pick only.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Several objects of
//! one cost part".
//!
//! Cost: a part that takes one object pays one compare.

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, emit::CYCLED};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::ViewId;

use super::super::super::choose::several as list;
use super::super::super::combat::{SlotSet, members};
use super::super::super::step::{self, Proposed};
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{frame_ability, xcost};
use super::{PART, Who, chosen_leg, dropped_pays, evidence, fit_set, kw, moved, pick, power_x};

/// Whether leg `l` moves two objects or more, each of the player's choice.
fn takes_several(l: &Leg) -> bool {
    let moves = matches!(
        l.kind,
        leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::DISCARD
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::CRAFT_EXILE
            | spell_legs::FORAGE
    ) || power_x::records(l.kind).is_some();
    moves && l.n > 1
}

/// Opens the pick list of leg `l` over the activation `f`, before the first pick, and says
/// whether it did. The caller has seen that enough objects fit.
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    who: Who,
) -> Result<bool, StepError> {
    let Some(n) = u8::try_from(l.n).ok().filter(|_| takes_several(l)) else {
        return Ok(false);
    };
    // CR 701.61a: a graveyard short of the cards leaves the Food, one pick.
    if l.kind == spell_legs::FORAGE && !kw::cards_pay(cx, l, who) {
        return Ok(false);
    }
    let mut cands = fit_set(cx, l, who);
    if let Some(dead) = super::dead_picks(cx, f, ab)? {
        let mut rest = cands;
        rest.iter_mut().zip(dead).for_each(|(c, d)| *c &= !d);
        // The part is owed whole, so nothing is hidden where too few would be left.
        if rest.iter().map(|w| w.count_ones()).sum::<u32>() >= u32::from(n) {
            cands = rest;
        }
    }
    list::open(cx, (f.at, who.0), &cands, Some(n)).map(|()| true)
}

/// After pick `si` of the list at `at`, for the activation `f`.
pub(in crate::control) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, f): (usize, FrameRef),
    si: usize,
) -> Result<(), StepError> {
    let ab = frame_ability(cx, f).ok_or(StepError::BadFrame(f.at))?;
    let leg = xcost::at_costs(cx, f, &ab, move |cx, ab| chosen_leg(cx, f, ab));
    let Some((l, _)) = leg else {
        return Err(StepError::BadFrame(f.at));
    };
    match l.kind {
        spell_legs::FORAGE => list::forage(cx, at, si, kw::mixes()),
        spell_legs::COLLECT_EVIDENCE => {
            cx.pull(ViewId::Chars)?;
            let set = list::picked(cx, at);
            let enough = evidence::total(cx, &set) >= i64::from(l.n);
            list::owe(cx, at, enough)
        }
        _ => Ok(()),
    }
}

/// Pays with what the finished list `picks` holds: the frame moves past the leg, the list
/// pops, and the objects move as one batch.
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
    let ab = frame_ability(cx, f).ok_or(StepError::BadFrame(f.at))?;
    let set = list::picked(cx, usize::from(picks.at));
    xcost::at_costs(cx, f, &ab, move |cx, ab| pay(cx, f, ab, &set))
}

/// [`deliver`] with the ability as its cost stage reads it.
fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    set: &SlotSet,
) -> Result<(), StepError> {
    let (l, part) = chosen_leg(cx, f, ab).ok_or(StepError::BadFrame(f.at))?;
    cx.pull(ViewId::Chars)?;
    // CR 400.7j: the numbers the leg records are the objects' as they are paid.
    for si in members(set, 0) {
        power_x::record_paid(cx, f, ab, &l, si)?;
        if power_x::records(l.kind).is_some() {
            power_x::record(cx, f, si, l.kind)?;
        }
    }
    let mut n = 0;
    for si in members(set, 0) {
        if let Some(ev) = row(cx, ab, &l, si) {
            step::stage(cx, n, ev)?;
            n += 1;
        }
    }
    // `run` found room for the next leg's index before it opened the list.
    let at = usize::from(f.at) + PART;
    cx.set(at, 1, u64::from((part & 15) + 1))?;
    cx.pop()?;
    if list::move_all(cx, f.at, n)? == Proposed::Done(0) {
        for i in 0..n {
            let Some(&ev) = cx.env.staged.get(i) else {
                break;
            };
            // CR 614.17c: nothing was paid, so the part asks again.
            if !dropped_pays(cx, &ev)? {
                return cx.set(at, 1, u64::from(part & 15));
            }
        }
    }
    for si in members(set, 0) {
        power_x::record_became(cx, f, ab, &l, si)?;
    }
    Ok(())
}

/// The move that pays leg `l` of `ab` with the object in `si`.
fn row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    l: &Leg,
    si: usize,
) -> Option<Event> {
    let incarnation = cx.g.regions().slots.get(si)?.incarnation;
    let o = ObjRef {
        slot: si as u16,
        incarnation,
    };
    match l.kind {
        leg::DISCARD => Some(discard_row(cx, ab, o)),
        k if pick::sacrifices(k) || power_x::records(k).is_some() => moved::sacrifice_row(cx, o),
        spell_legs::FORAGE if kw::on_battlefield(cx, si) => moved::sacrifice_row(cx, o),
        // A forage's cards and evidence are exiled.
        k => Some(moved::move_row(cx, o, moved::exiles(k).unwrap_or(true))),
    }
}

/// The discard of `o` that pays a cost of `ab` (CR 701.9a).
pub(super) fn discard_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    o: ObjRef,
) -> Event {
    let r = cx.g.regions();
    let owner = (r.slots.get(usize::from(o.slot))).map_or(0, |s| s.owner());
    let mut to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
    // Engine point (CR 701.9a): wrong, a card discarded as a cost is exiled.
    if gx_state::mutant::on("discard-cost-exiles-the-card") {
        to = pack_dest(zone::exile(r.n), Pos::Top);
    }
    let ev = Event::zone_move(0, o.to_u32(), to, Cause::Discard);
    // CR 702.29c: a discard paid as a cycling cost is marked.
    if ab.zone & super::super::hand::CYCLING != 0 {
        ev.with_flags(CYCLED)
    } else {
        ev
    }
}
