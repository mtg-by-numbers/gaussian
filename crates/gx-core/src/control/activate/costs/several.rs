//! `gx-core::control::activate::costs::several`: a cost part of an activation, or of a
//! payment made as an ability resolves, that moves two objects or more (CR 602.2b, 601.2h,
//! 118.3): they are picked in one list ([`list`]) and move as one batch (CR 603.2c,
//! 603.10a, D4).
//!
//! Several parts that one action pays go the same way, with the source where they take it: [`together`].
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

use gx_prog::part::{Does, Takes, To};
use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::ViewId;

use super::super::super::choose::several as list;
use super::super::super::combat::{SlotSet, members};
use super::super::super::step::{self, Proposed};
use super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{SLOT_WORDS, frame_ability, xcost};
use super::{
    PART, Who, among, chosen_leg, dropped_pays, event, evidence, fit_set, fits, kw, pick, power_x,
    together, who,
};

/// Whether leg `l` moves or shows two objects or more, each of the player's choice.
pub(in crate::control) fn takes_several(l: &Leg) -> bool {
    let p = l.part();
    // CR 701.20a: a card that is shown stays, so the list holds what is picked already.
    let one = p.does == Does::Show && !gx_state::mutant::on("card-is-shown-twice");
    matches!(p.takes, Takes::Pick | Takes::Group)
        && (p.gives() || one)
        && p.to != To::Library
        && l.n > 1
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
    if l.part().takes == Takes::Group {
        cands = pick::group(cx, l, (&cands, &[0; SLOT_WORDS]));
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
    let (acts, leg) = xcost::at_costs(cx, f, &ab, move |cx, ab| {
        let i = cx.read(usize::from(f.at) + PART, 1) as usize & 15;
        let Some(legs) = together::action(ab, i) else {
            return (Ok(false), chosen_leg(cx, f, ab));
        };
        let w = who(cx, f, ab);
        (together::after(cx, at, w, legs).map(|()| true), None)
    });
    if acts? {
        return Ok(());
    }
    let Some((l, _)) = leg else {
        return Err(StepError::BadFrame(f.at));
    };
    match l.kind {
        spell_legs::FORAGE => list::forage(cx, at, si, kw::mixes()),
        _ if by_total(&l) => stop_at_total(cx, at, &l),
        _ if l.part().among() => among::picked(cx, (at, f), si),
        _ if l.part().takes == Takes::Group => keep_group(cx, at, &l),
        _ => Ok(()),
    }
}

/// After a pick of the list at `at`: it keeps the objects with which what is picked can still pay the group `l`.
fn keep_group<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    l: &Leg,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let (all, taken) = (list::marked(cx, at), list::picked(cx, at));
    let keep = pick::group(cx, l, (&all, &taken));
    let mut gone = all;
    let kept = keep.iter().zip(&taken);
    gone.iter_mut()
        .zip(kept)
        .for_each(|(g, (k, t))| *g &= !(k | t));
    list::without(cx, at, &gone).map(|_| ())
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
    xcost::at_costs(cx, f, &ab, move |cx, ab| pay(cx, f, ab, Some(&set))).map(|_| ())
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
        // One list for several parts is asked anew.
        let i = cx.read(usize::from(f.at) + PART, 1) as usize & 15;
        if together::action(ab, i).is_some() {
            return Ok(false);
        }
        let (l, _) = chosen_leg(cx, f, ab).ok_or(StepError::BadFrame(f.at))?;
        // A list by total power counts what each creature had when it was picked.
        // Of a group, what is left may go together no more.
        if spell_legs::taps_power(l.kind) || l.part().takes == Takes::Group {
            return Ok(false);
        }
        let w = who(cx, f, ab);
        let (fits, mut gone) = (fit_set(cx, &l, w), list::marked(cx, at));
        gone.iter_mut().zip(fits).for_each(|(g, f)| *g &= !f);
        let picked = list::picked(cx, at);
        if gone.iter().zip(picked).any(|(g, p)| g & p != 0) {
            return Ok(false);
        }
        let enough = list::without(cx, at, &gone)?;
        Ok(if l.part().among() {
            among::left(cx, at, l.n)
        } else {
            enough
        })
    })?;
    if stays {
        return Ok(());
    }
    cx.pop()?;
    let part = usize::from(f.at) + PART;
    let leg = cx.read(part, 1) & 15;
    cx.set(part, 1, leg)
}

/// Pays the part the frame is at, and those that one action pays with it ([`together`]), and says whether
/// anything was paid: with what the pick list on top holds, `set`, and with the source where they take it.
/// With no `set` no list is open.
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    set: Option<&SlotSet>,
) -> Result<bool, StepError> {
    let at = usize::from(f.at) + PART;
    let part = cx.read(at, 1) as u8 & 15;
    let i = usize::from(part);
    let one = ab.costs.get(i..=i);
    let legs = together::action(ab, i).or(one);
    let legs = legs.ok_or(StepError::BadFrame(f.at))?;
    cx.pull(ViewId::Chars)?;
    let (w, by) = (who(cx, f, ab), event::by(cx, f, ab));
    // Each object with a part that may take it: where two may, both send it to the same place.
    let picks = |l: &&Leg| l.part().picked();
    let of = |cx: &mut Ctx<'_, '_, J, L, G, C>, si: usize| {
        let mut fit = legs.iter().filter(picks);
        let first = fit.clone().next();
        fit.find(|l| legs.len() == 1 || fits(cx, l, w, si))
            .or(first)
    };
    let set = set.copied();
    let picked = set.unwrap_or([0; SLOT_WORDS]);
    // CR 400.7j: the numbers the leg records are the objects' as they are paid.
    for si in members(&picked, 0) {
        let Some(l) = of(cx, si) else {
            continue;
        };
        power_x::record_paid(cx, f, ab, l, si)?;
        if l.part().records() {
            power_x::record(cx, f, si, l.kind)?;
        }
    }
    let mut n = 0;
    for si in members(&picked, 0) {
        if let Some(l) = of(cx, si) {
            n = event::stage(cx, n, (l.kind, l.n), si, by)?;
        }
    }
    for l in legs.iter().filter(|l| l.part().gives_source()) {
        if let Some(ev) = event::paying(cx, (l.kind, l.n), ObjRef::from_u32(by.src), by) {
            step::stage(cx, n, ev)?;
            n += 1;
        }
    }
    let moves = n;
    for l in legs {
        n = evidence::collected(cx, n, (l.kind, w.0))?;
    }
    // `run` found room for the next leg's index before it opened the list.
    cx.set(at, 1, u64::from(part) + legs.len() as u64)?;
    if set.is_some() {
        cx.pop()?;
    }
    if list::move_all(cx, f.at, n)? == Proposed::Done(u16::from(n > moves)) {
        for i in 0..moves {
            let Some(&ev) = cx.env.staged.get(i) else {
                break;
            };
            // CR 614.17c: nothing was paid, so the part asks again.
            if !dropped_pays(cx, &ev)? {
                cx.set(at, 1, u64::from(part))?;
                return Ok(false);
            }
        }
    }
    for l in legs.iter().filter(picks) {
        for si in members(&picked, 0) {
            power_x::record_became(cx, f, ab, l, si)?;
        }
    }
    Ok(true)
}
