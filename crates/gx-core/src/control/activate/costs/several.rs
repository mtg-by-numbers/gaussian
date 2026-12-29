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

use gx_prog::part::{Takes, To};
use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::ViewId;

use super::super::super::choose::several as list;
use super::super::super::combat::{SlotSet, members};
use super::super::super::step::Proposed;
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{frame_ability, xcost};
use super::{PART, Who, chosen_leg, dropped_pays, event, evidence, fit_set, kw, power_x, who};

/// Whether leg `l` moves two objects or more, each of the player's choice.
pub(in crate::control) fn takes_several(l: &Leg) -> bool {
    let p = l.part();
    p.takes == Takes::Pick && p.gives() && p.to != To::Library && l.n > 1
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
        _ if by_total(&l) => stop_at_total(cx, at, &l),
        _ => Ok(()),
    }
}

/// Whether leg `l` moves any number of objects whose numbers total `n` (CR 701.59a).
pub(in crate::control) fn by_total(l: &Leg) -> bool {
    let p = l.part();
    p.takes == Takes::Sum && p.gives()
}

/// After a pick of the list at `at`: the picks may stop once their total pays `l` ([`by_total`]).
pub(in crate::control) fn stop_at_total<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    l: &Leg,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let set = list::picked(cx, at);
    let enough = evidence::enough(cx, &set, l);
    list::owe(cx, at, enough)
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

/// After a player left in the middle of a payment (CR 104.3a, 800.4a): what the open pick list on top
/// holds that can no longer be given is off it. When such an object was picked, or too few are left,
/// the list closes, and the cost stage asks for this part from the start or finds that it can't be
/// paid. Picks move nothing, so none has to be taken back.
#[cold]
pub(in crate::control) fn departed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let Some(top) = cx.top() else {
        return Ok(());
    };
    // Engine point (CR 118.3): wrong, what left with its player still pays.
    let Some(f) =
        list::activation(cx, top).filter(|_| !gx_state::mutant::on("departed-pick-still-pays"))
    else {
        return Ok(());
    };
    let ab = frame_ability(cx, f).ok_or(StepError::BadFrame(f.at))?;
    let at = usize::from(top.at);
    cx.pull(ViewId::Chars)?;
    let stays = xcost::at_costs(cx, f, &ab, |cx, ab| -> Result<bool, StepError> {
        let (l, _) = chosen_leg(cx, f, ab).ok_or(StepError::BadFrame(f.at))?;
        // A list by total power counts what each creature had when it was picked.
        if spell_legs::taps_power(l.kind) {
            return Ok(false);
        }
        let w = who(cx, f, ab);
        let (fits, mut gone) = (fit_set(cx, &l, w), list::marked(cx, at));
        gone.iter_mut().zip(fits).for_each(|(g, f)| *g &= !f);
        let picked = list::picked(cx, at);
        if gone.iter().zip(picked).any(|(g, p)| g & p != 0) {
            return Ok(false);
        }
        list::without(cx, at, &gone)
    })?;
    if stays {
        return Ok(());
    }
    cx.pop()?;
    let part = usize::from(f.at) + PART;
    let leg = cx.read(part, 1) & 15;
    cx.set(part, 1, leg)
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
        if l.part().records() {
            power_x::record(cx, f, si, l.kind)?;
        }
    }
    let (mut n, by) = (0, event::by(cx, f, ab));
    for si in members(set, 0) {
        n = event::stage(cx, n, (l.kind, l.n), si, by)?;
    }
    let moves = n;
    if l.kind == spell_legs::COLLECT_EVIDENCE {
        let seat = who(cx, f, ab).0;
        n = evidence::collected(cx, n, seat)?;
    }
    // `run` found room for the next leg's index before it opened the list.
    let at = usize::from(f.at) + PART;
    cx.set(at, 1, u64::from((part & 15) + 1))?;
    cx.pop()?;
    if list::move_all(cx, f.at, n)? == Proposed::Done(u16::from(n > moves)) {
        for i in 0..moves {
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
