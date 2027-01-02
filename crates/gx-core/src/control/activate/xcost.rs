//! `gx-core::control::activate::xcost`: the `{X}` of an activated ability's
//! mana cost (CR 107.3a, 107.3k, 602.2b, 601.2b, 601.2f), carried as one
//! [`leg::X_MANA`] leg whose `n` counts the `{X}` symbols.
//!
//! The activator announces X first at stage [`super::stage::ANNOUNCE`],
//! before any hybrid symbol (CR 601.2b), as one `Choose` decision listing
//! 0 to the largest X it can pay ([`max`]). The answer is written as the
//! cast's is: onto the ability's stack object as its `cast_x` (`StackWord`
//! pool `stack_word::X`, which `resolve` reads into `ctx.x`), and onto the
//! frame's cost plan `x`. Stage `TOTAL` adds `n` times X to the generic part
//! (CR 601.2f), or, where only mana of one colour may be spent on X, to the part of that colour
//! ([`pays_as`]). A mana ability never compiles with the leg.
//!
//! A `-X` loyalty cost ([`spell_legs::LOYALTY_REMOVE_X`], CR 606.4, 107.3k)
//! announces X the same way, with no `{X}` symbol: the leg removes `n` times X
//! loyalty counters, so X is at most the counters over `n` (CR 606.6).
//!
//! A tap of X permanents ([`spell_legs::TAP_UNTAPPED_X`], CR 107.3a, 602.2b)
//! announces X likewise: at most what the whole cost leaves of the untapped
//! permanents that pass ([`pays_at`]). The cost stage reads the leg as a
//! [`leg::TAP_UNTAPPED`] of that X ([`at_costs`]). A sacrifice of X permanents
//! ([`spell_legs::SACRIFICE_X`], CR 701.21a) is the same, read as a
//! [`leg::SACRIFICE`] of that X. A removal of X counters from the source
//! ([`spell_legs::REMOVE_COUNTERS_SELF_X`], CR 122.8) is too, X at most what the source has; of
//! all its counters nobody announces a number: it is counted and kept as the part is paid ([`keep`]).
//! A mana ability has this X alone ("remove any number of storage counters"): its frame starts at the
//! announcement and keeps the number, as no object of its own is on the stack (CR 605.3b).
//!
//! Cost: an ability without the leg pays one scan of its legs.

use gx_prog::part::{self, Takes};
use gx_prog::spell::{self, Ability, GENERIC, Leg, Pips, Spell, leg};
use gx_prog::spell_legs;
use gx_state::event::EventKind as K;
use gx_state::event::emit::stack_word;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::cast::candidates::feasible::x;
use super::super::question::packed::window;
use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::afford::Afford;
use super::{PLAN, X_AT, flex, targets};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Whether X is announced yet (`CostPlan.legs[1]`'s high byte).
const DONE_AT: usize = PLAN + 25;

/// How many `{X}` symbols `ab`'s cost has; 0 for none.
pub(super) fn count(ab: &Ability<'_>) -> u8 {
    // Engine point (CR 107.3k): wrong, the cost's {X} is dropped.
    if gx_state::mutant::on("activated-x-dropped") {
        return 0;
    }
    ab.costs
        .iter()
        .find(|l| l.kind == leg::X_MANA)
        .map_or(0, |l| spell::x_symbols(l.n))
}

/// The least X the activator of `ab` may announce (CR 107.3a, 601.2b, 602.2b;
/// [`spell_legs::least_x`]): the list of plays, the question whether the cost can be paid and the
/// announcement all start there.
pub(super) fn least(ab: &Ability<'_>) -> u8 {
    // Engine point (wrong): X may be 0 for every ability.
    if gx_state::mutant::on("activated-x-may-be-none") {
        return 0;
    }
    ab.costs.iter().map(spell_legs::least_x).max().unwrap_or(0)
}

/// The part of a cost that the X of `ab` is paid in: generic mana, or the one colour that may be spent on it
/// (CR 107.3a, 107.4b, 118.3a).
fn pays_as(ab: &Ability<'_>) -> usize {
    let place = |l: &Leg| spell::x_place(l.n);
    let place = ab
        .costs
        .iter()
        .find(|l| l.kind == leg::X_MANA)
        .map_or(GENERIC, place);
    // Engine point: wrong, any mana pays for X.
    if place != GENERIC && gx_state::mutant::on("x-of-one-colour-is-any") {
        return GENERIC;
    }
    place
}

/// Whether `ab` has a `-X` loyalty cost (CR 606.4, 107.3k).
pub(super) fn loyalty_x(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| l.kind == spell_legs::LOYALTY_REMOVE_X)
}

/// The kind a leg paid as many times as the X announced is paid as ([`gx_prog::part`]): a tap of X
/// is a [`leg::TAP_UNTAPPED`], a sacrifice of X a [`leg::SACRIFICE`] (CR 107.3a).
fn plain(l: &Leg) -> Option<u8> {
    let p = l.part();
    let of_x = matches!(p.takes, Takes::PickX | Takes::Source) && p.plain != l.kind;
    (of_x && !spell_legs::takes_all_counters(l)).then_some(p.plain)
}

/// Leg `l` as the plain leg `kind` of X as `x`.
fn of_x(l: &Leg, kind: u8, x: u8) -> Leg {
    let one = match kind {
        leg::TAP_UNTAPPED => gx_state::mutant::on("x-tap-taps-one"),
        leg::SACRIFICE => gx_state::mutant::on("x-sacrifice-takes-one"),
        leg::REMOVE_COUNTERS_SELF => gx_state::mutant::on("x-counters-takes-one"),
        spell_legs::EXILE_FROM_GRAVEYARD => gx_state::mutant::on("x-exile-takes-one"),
        k if spell_legs::crafts(k) => gx_state::mutant::on("x-craft-takes-one"),
        part::REVEAL => gx_state::mutant::on("x-reveal-shows-one"),
        part::PAY_ENERGY => gx_state::mutant::on("x-energy-pays-one"),
        leg::LIFE => gx_state::mutant::on("x-life-of-an-ability-pays-one"),
        spell_legs::HELPED => gx_state::mutant::on("x-helped-for-one"),
        _ => false,
    };
    let x = u16::from(if one { x.min(1) } else { x });
    let n = if kind == leg::REMOVE_COUNTERS_SELF {
        l.n & 0xFF00 | x
    } else {
        (l.n & 0xFF).saturating_mul(x)
    };
    Leg { kind, n, ..*l }
}

/// Whether `ab` taps or sacrifices X permanents or removes X counters (CR 107.3a, 602.2b).
pub(super) fn tap_x(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| plain(l).is_some())
}

/// Whether the activator announces an X for `ab` (CR 107.3a, 107.3k, 602.2b).
pub(super) fn announces(ab: &Ability<'_>) -> bool {
    count(ab) > 0 || loyalty_x(ab) || tap_x(ab) || reads_x(ab)
}

/// The X of the ability `ab` of frame `f`, if it has one that is announced.
pub(in crate::control) fn said<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Option<u8> {
    (announces(ab) && !pending(cx, f, ab)).then(|| announced(cx, f))
}

/// `costs::NIBBLE`: most legs in a cost.
const LEGS: usize = 15;

/// `body` on `ab` with each leg of X ([`plain`]) as the plain leg of `n` times `x` (CR 107.3a,
/// 602.2b); `ab` itself when it has none.
#[cold]
#[inline(never)]
pub(super) fn resolved<R>(ab: &Ability<'_>, x: u8, body: impl FnOnce(&Ability<'_>) -> R) -> R {
    let Some(&first) = ab
        .costs
        .first()
        .filter(|_| tap_x(ab) && ab.costs.len() <= LEGS)
    else {
        return body(ab);
    };
    let mut legs = [first; LEGS];
    for (d, l) in legs.iter_mut().zip(ab.costs) {
        *d = plain(l).map_or(*l, |kind| of_x(l, kind, x));
    }
    let one = Ability {
        costs: legs.get(..ab.costs.len()).unwrap_or(&[]),
        // CR 107.3a: the mana the mana bar leaves the legs, X included.
        cost: with_x(ab, x),
        // CR 107.5: the source's own `{T}` takes it out of the candidates.
        tap: ab.tap && !gx_state::mutant::on("x-tap-counts-the-source"),
        ..*ab
    };
    body(&one)
}

/// `body` on `ab` with each scaled cost-only leg (`SCALE_ON`) multiplied by its count (CR 702.24a).
fn scaled_cost_only<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &Ability<'_>) -> R,
) -> R {
    use crate::exec::pay::{SCALE_AT, SCALE_ON, scale_legs};
    let cost_only = cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::COST_ONLY != 0;
    let s = if cost_only {
        cx.read(f.at as usize + SCALE_AT, 2) as u16
    } else {
        0
    };
    if s & SCALE_ON == 0 || ab.costs.is_empty() {
        return body(cx, ab);
    }
    let mut buf = [gx_prog::spell::Leg {
        kind: 0,
        n: 0,
        filter: gx_prog::filter::Filter::ANY,
    }; LEGS];
    let Some(len) = scale_legs(ab.costs, u32::from(s & !SCALE_ON), &mut buf) else {
        return body(cx, ab);
    };
    let one = Ability {
        costs: buf.get(..len).unwrap_or(&[]),
        ..*ab
    };
    body(cx, &one)
}

/// `body` on `ab` as the cost stage of frame `f` reads it ([`resolved`]). `body`
/// takes `f` by value (`move`): borrowed, each answer of any frame copies it first.
#[inline]
pub(super) fn at_costs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &Ability<'_>) -> R,
) -> R {
    // CR 107.3a, 602.2b: a leg whose filter compares with X reads the announced
    // one, and only while this stage runs.
    let reads = reads_x(ab);
    let was = cx.cost_x;
    if reads {
        cx.cost_x = gx_prog::filter::x_i16(u32::from(announced(cx, f)));
    }
    let out = if tap_x(ab) {
        let x = announced(cx, f);
        resolved(ab, x, |r| body(cx, r))
    } else {
        scaled_cost_only(cx, f, ab, body)
    };
    cx.cost_x = was;
    out
}

/// Whether a leg of `ab` compares its filter with the announced X (CR 107.3a,
/// 602.2b): "sacrifice an artifact with mana value X".
pub(super) fn reads_x(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.filter.reads_x())
}

/// Whether `seat` pays `ab` from `slot` with X as `x` (CR 107.3a, 602.2b): its
/// mana and the permanents its tap of X takes, together. The one test that
/// bounds X in the listing ([`super::targets`]) and the announcement ([`max`]).
pub(super) fn pays_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    x: u8,
    af: &mut Afford,
) -> Result<bool, StepError> {
    pays_at_as(cx, (seat, slot), (ab, false), x, af)
}

/// [`pays_at`], with `made` true for a cost-only frame (such as turning face
/// up for a morph cost with `{X}`, CR 702.37e, 106.6) so restricted mana uses
/// `admit::cost_only` rather than `admit::listing`.
fn pays_at_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (ab, made): (&Ability<'_>, bool),
    x: u8,
    af: &mut Afford,
) -> Result<bool, StepError> {
    resolved(ab, x, |r| {
        let one = Ability {
            cost: with_x(ab, x),
            ..kept_at(r, x)
        };
        // No mana cost: `pays` never reads the legs, so a tap leg is asked here.
        if tap_x(ab) && !super::costs::payable(cx, seat, slot, &one) {
            return Ok(false);
        }
        if flex::any(&one) {
            flex::pays(cx, seat, slot, (&one, made), af)
        } else if made {
            let admit = crate::control::admit::cost_only(cx, (slot, one.effect.routine), &one.cost);
            super::afford::pays_with_admit(cx, seat, slot, &one, af, admit)
        } else {
            super::afford::pays(cx, seat, slot, &one, af)
        }
    })
}

/// Whether `seat` can pay the least X that ability `ab` (at place `at` of the object in `slot`, its index
/// plus one, 0 when unknown) allows, `from`: the count of its mana, else the payment search, which asks
/// about that X too (CR 107.3a, 601.2g, 602.2b).
#[cold]
#[inline(never)]
pub(super) fn pays_least<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    from: u8,
    af: &mut Afford,
) -> Result<bool, StepError> {
    let offered = super::super::question::offered::activation;
    if !pays_at(cx, (seat, slot), ab, from, af)? {
        return Ok(at > 0 && offered(cx, seat, (slot, at - 1)) == Some(true));
    }
    // CR 118.3, 601.2h: what the count makes mana of may be one of the X objects too.
    // Engine point: wrong, the count of the mana is believed.
    let sure = !tap_x(ab) || gx_state::mutant::on("least-x-counted-twice");
    Ok(sure
        || resolved(ab, from, |r| {
            !super::afford::counted_twice(cx, (seat, slot, at), r, af)
        }))
}

/// The largest X a `-X` loyalty cost allows: `n` X loyalty counters removed
/// may not pass the source's counters (CR 606.6, 107.3a), and is 0 while `seat` can't
/// remove one (CR 614.17b); no cap without the leg, or for a leg that removes none (`n == 0`).
pub(super) fn loyalty_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> u32 {
    let per = ab
        .costs
        .iter()
        .find(|l| l.kind == spell_legs::LOYALTY_REMOVE_X)
        .map_or(0, |l| u32::from(l.n));
    if per == 0 || gx_state::mutant::on("loyalty-x-uncapped") {
        return u32::MAX;
    }
    if super::costs::cant_loyalty(cx, (slot, seat), gx_prog::spell::leg::LOYALTY_REMOVE, 1) {
        return 0;
    }
    super::costs::loyalty_counters(cx.g, slot) / per
}

/// Whether X is still to be announced.
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> bool {
    announces(ab) && cx.read(f.at as usize + DONE_AT, 1) == 0
}

/// The X announced so far, 0 before its decision, or the one supposed for it (CR 107.3a).
pub(super) fn announced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    cx.x_of(f) as u8
}

/// The X announced for a morph/disguise turn-face-up special action whose
/// `TURN_FACE_UP` op is currently running (CR 107.3, 702.37e); 0 when turned
/// face up by an effect without paying a morph cost.
pub(crate) fn of_turn_up<G: EmitStore + ?Sized>(g: &mut G) -> u16 {
    use crate::control::{FrameKind, frame_at};
    let r = g.regions();
    let Some(f) = frame_at(r.frames, r.control.used, r.control.top) else {
        return 0;
    };
    if f.kind != FrameKind::Activate {
        return 0;
    }
    let at = usize::from(f.at);
    let flags = r.frames.get(at + super::FLAGS).copied().unwrap_or(0);
    let ab = r
        .frames
        .get(at + super::ABILITY..at + super::ABILITY + 2)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u16::from_le_bytes);
    if flags & super::flag::COST_ONLY == 0 || ab != crate::control::special::COST_KEY {
        return 0;
    }
    let x = at + X_AT;
    r.frames
        .get(x..x + 2)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

/// The X announced for the ability whose cost is being paid (CR 107.3a, 602.2b), 0 for one with no X:
/// the innermost activation, for a choice about the cost may stand above it.
pub(crate) fn of_cost_paid<G: EmitStore + ?Sized>(g: &mut G) -> u16 {
    use crate::control::{FrameKind, frame_at};
    let r = g.regions();
    let mut at = r.control.top;
    for _ in 0..r.control.depth {
        let Some(f) = frame_at(r.frames, r.control.used, at) else {
            break;
        };
        if f.kind == FrameKind::Activate {
            let x = usize::from(f.at) + X_AT;
            let x = r.frames.get(x..x + 2).and_then(|b| b.try_into().ok());
            return x.map_or(0, u16::from_le_bytes);
        }
        at = f.below;
    }
    0
}

/// The mana that X as `x` adds to the cost of `ab`: `x` for each `{X}`, less what other objects take off beyond the
/// generic mana of the cost itself (CR 107.3a, 601.2f; [`Ability::cut_left`]), whatever may pay for it ([`pays_as`]).
fn mana(ab: &Ability<'_>, x: u8) -> u8 {
    ab.after_cut(count(ab).saturating_mul(x))
}

/// The generic mana X as `x` leaves in the cost of `ab`: the carried reductions come off it, the floor met
/// and never above what the cost has (CR 107.3a, 601.2f); X itself when the reduction is lost.
fn x_generic(ab: &Ability<'_>, x: u8) -> u8 {
    let added = count(ab).saturating_mul(x);
    if gx_state::mutant::on("ability-cost-floor-x-lost") {
        return ab.cost[GENERIC].saturating_add(added);
    }
    super::costs::reduce::with_added(ab, added).0
}

/// `ab` with what the floor of a reduction still keeps from it once X is `x` (CR 107.3a, 601.2f), its cost as it was.
pub(super) fn kept_at<'p>(ab: &Ability<'p>, x: u8) -> Ability<'p> {
    if ab.floor_cut() == 0 || pays_as(ab) != GENERIC {
        return *ab;
    }
    let added = count(ab).saturating_mul(x);
    ab.with_floor_cut(super::costs::reduce::with_added(ab, added).1)
}

/// `ab`'s cost with X as `x` (CR 107.3a).
pub(super) fn with_x(ab: &Ability<'_>, x: u8) -> Pips {
    let mut c = ab.cost;
    if pays_as(ab) == GENERIC {
        c[GENERIC] = x_generic(ab, x);
    } else if let Some(g) = c.get_mut(pays_as(ab)) {
        *g = g.saturating_add(mana(ab, x));
    }
    c
}

/// `x` for each `{X}` of `ab` added to its part of `total` (CR 107.3a, 601.2f, [`pays_as`]).
pub(super) fn add(ab: &Ability<'_>, x: u8, total: &mut Pips) {
    if pays_as(ab) == GENERIC {
        let base = i32::from(ab.cost[GENERIC]);
        let cur = i32::from(total[GENERIC]);
        let fin = i32::from(x_generic(ab, x));
        total[GENERIC] = u8::try_from((cur - base + fin).max(0)).unwrap_or(u8::MAX);
    } else if let Some(g) = total.get_mut(pays_as(ab)) {
        *g = g.saturating_add(mana(ab, x));
    }
}

/// How many generic mana what helps can pay for the ability of frame `f` with the X that is announced or supposed
/// (CR 107.3a, 701.67a), 0 where nothing helps.
#[cold]
#[inline(never)]
pub(in crate::control) fn helped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u8 {
    // Engine point (CR 701.67a): wrong, X is as much as the mana alone pays.
    if gx_state::mutant::on("announced-x-without-helpers") {
        return 0;
    }
    super::frame_ability(cx, f)
        .and_then(|ab| at_costs(cx, f, &ab, |_, ab| super::stages::helps(ab)))
        .unwrap_or(0)
}

/// Whether the ability of frame `f`, whose X is not announced yet, can be paid for with X as `x`: the
/// payment search says it, as it does for the list of plays, and the count of the mana where that is exact
/// or the search has no answer (CR 107.3a, 601.2b, 601.2g, 602.2b). What makes mana as it is given up is
/// not among the X objects too (CR 601.2h).
fn pays_begun<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat, slot): (FrameRef, u8, u16),
    ab: &Ability<'_>,
    x: u8,
    af: &mut Afford,
) -> Result<bool, StepError> {
    // CR 602.2b, 605.3a: the list has asked for the mana of a mana ability, and it can be made after the X is said.
    let late = !gx_state::mutant::on("mana-ability-x-asks-for-its-mana");
    if ab.mana && count(ab) == 0 && late {
        return Ok(resolved(ab, x, |r| {
            super::costs::payable(cx, seat, slot, r)
        }));
    }
    let made = cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::COST_ONLY != 0;
    let counted = pays_at_as(cx, (seat, slot), (ab, made), x, af)?;
    let sure = resolved(ab, x, |r| {
        // The search is not asked where the cost takes more objects than there are, and its mana brings none.
        let few = tap_x(ab) && !counted && !super::costs::comes(r);
        // CR 701.67a: the count has nothing of what helps.
        let helps = !counted && super::stages::helps(r).is_some();
        !helps && (few && !super::costs::payable(cx, seat, slot, r) || af.sure(r))
    });
    // The count leaves out what its own source makes without a tap, and what that takes from the source.
    let sure = sure && !super::afford::beside(cx, slot);
    // An object pays a leg that compares with X at one X alone: `allowed` asks for each.
    if sure || reads_x(ab) {
        return Ok(counted);
    }
    let mut total = super::costs::reduce::total(cx, seat, slot, ab)?;
    add(ab, x, &mut total);
    let said = cx.supposing(f, x.into(), |cx| {
        flex::searched(cx, (f, seat), ab, (total, 0), 0)
    });
    Ok(said.unwrap_or(counted))
}

/// The largest X the activator can pay (CR 107.3a, 602.2b; 05 "X max"):
/// a binary search over X, paying being monotone in it, each step the
/// test of the list of plays with that X (its hybrid symbols' options included).
fn max<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Result<u8, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + super::SEAT, 1) as u8;
    let src = ObjRef::from_u32(cx.read(at + super::OBJ, 4) as u32);
    let cap = u8::try_from(loyalty_cap(cx, (seat, src.slot), ab)).unwrap_or(u8::MAX);
    let taps = tap_x(ab);
    if count(ab) == 0 && !taps {
        return Ok(cap);
    }
    let mut af = Afford::new();
    let fixed = ab.cost.get(pays_as(ab)).copied().unwrap_or(0);
    let by_mana = (u8::MAX - fixed).checked_div(count(ab)).unwrap_or(u8::MAX);
    let (mut lo, mut hi) = (0u8, by_mana);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if pays_begun(cx, (f, seat, src.slot), ab, mid, &mut af)? {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Ok(lo.min(cap))
}

/// The X up to `hi` the ability's X-reading targets allow (CR 601.2b, 601.2c,
/// 602.2b): each must keep a legal candidate; every X when none reads X.
fn allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    hi: u8,
) -> Result<x::XSet, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + super::SEAT, 1) as u8;
    let src = cx.read(at + super::OBJ, 4) as u32;
    let me = match on_stack(cx, f) {
        ObjRef::NONE => u16::MAX,
        o => o.slot,
    };
    let spell = Spell { x: 1, ..ab.effect };
    let mut xs = x::allowed(cx, &spell, (me, seat, src), hi)?;
    // CR 107.3a, 601.2b, 602.2b: nor an X no object can pay a leg with.
    if reads_x(ab) && !gx_state::mutant::on("cost-x-offers-unpayable") {
        let who = super::costs::who(cx, f, ab);
        for w in 0..=u16::from(hi) / 64 {
            xs.and(w, legs_window(cx, who, ab, w));
        }
    }
    // CR 601.2b: "one or more" and "X can't be 0" are no 0.
    if !gx_state::mutant::on("x-counters-offers-none") {
        xs.and(0, !0 << (least(ab) & 63));
    }
    // CR 601.2g: nor one with which the payment that a mana ability is for can't be finished.
    let asks = ab.mana && !cx.env.planned;
    if asks && !gx_state::mutant::on("mana-ability-x-too-small-is-offered") {
        let mut left = xs;
        window::Window::no_x(cx, f, hi, |x| {
            left.and(u16::from(x) / 64, !(1 << (x % 64)));
        });
        // The ability is under way: it has some X.
        if (0..=hi).any(|x| left.has(x.into())) {
            xs = left;
        }
    }
    Ok(xs)
}

/// The X values of window `w` (64 values, CR 107.3a) at which every leg of
/// `ab` that compares with X has an object to pay it (CR 602.2b).
pub(super) fn legs_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: super::costs::Who,
    ab: &Ability<'_>,
    w: u16,
) -> u64 {
    let mut m = !0;
    for l in ab.costs.iter().filter(|l| l.filter.reads_x()) {
        m &= super::costs::x_window(cx, l, who, w * 64);
    }
    m
}

/// Whether some X pays `ab` whose legs compare with X (CR 107.3a, 601.2c, 602.2b):
/// an X some object of each leg pays with, that leaves the targets a candidate
/// and that the activator's mana covers; the least such X is priced as the
/// announcement would ([`max`] pays by the same test).
pub(super) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, src): (u8, u16, u32),
    ab: &Ability<'_>,
) -> bool {
    let spent = super::costs::spent(cx, (seat, slot), ab);
    let who = (
        seat,
        slot,
        spent,
        ab.tap.then_some(super::costs::Outer::gone(slot)),
        None,
    );
    let spell = Spell { x: 1, ..ab.effect };
    let cap = loyalty_cap(cx, (seat, slot), ab).min(u32::from(u8::MAX));
    let least = least(ab);
    let mut af = Afford::new();
    for w in 0..=cap as u16 / 64 {
        let m = legs_window(cx, who, ab, w);
        for b in (0..64u16).filter(|b| m >> b & 1 != 0) {
            let x = w * 64 + b;
            if u32::from(x) > cap {
                return false;
            }
            if x < u16::from(least) {
                continue;
            }
            let ok = x::allows(cx, &spell, (u16::MAX, seat, src), x, false).unwrap_or(false);
            if ok && (x == 0 || pays_at(cx, (seat, slot), ab, x as u8, &mut af).unwrap_or(false)) {
                return true;
            }
        }
    }
    false
}

/// The announcement's list: X from 0 to [`max`], as `CHOOSE | X`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let hi = max(cx, f, ab)?;
    let xs = allowed(cx, f, ab, hi)?;
    for v in 0..=u32::from(hi).min(crate::legal::LIST as u32) {
        if !xs.has(v) {
            continue;
        }
        if !sink.push(code(class::CHOOSE, v)) {
            break;
        }
    }
    Ok(())
}

/// Records the announced X on the frame and the ability's stack object.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    action: u32,
) -> Result<(), StepError> {
    let v = arg_of(action);
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let hi = max(cx, f, ab)?;
    if v > u32::from(hi) || !allowed(cx, f, ab, hi)?.has(v) {
        return Err(StepError::OutOfRange);
    }
    cx.set(f.at as usize + DONE_AT, 1, 1)?;
    keep(cx, f, v)
}

/// The object on the stack of the ability of frame `f`: a mana ability has none (CR 605.3b).
fn on_stack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    let fl = cx.read(f.at as usize + super::FLAGS, 1) as u8;
    if fl & super::flag::NO_STACK != 0 {
        return ObjRef::NONE;
    }
    targets::stack_obj(cx, f)
}

/// Keeps `v` as the X of the ability of frame `f`: on the frame, and on its stack object, where its
/// effect and a copy of it read the number (CR 107.3a, 707.10).
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    v: u32,
) -> Result<(), StepError> {
    cx.set(f.at as usize + X_AT, 2, u64::from(v))?;
    let o = on_stack(cx, f);
    if o == ObjRef::NONE {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::X, 0, 1));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The announced X added to its part of `cost`, once per `{X}` (CR 601.2f, [`pays_as`]).
pub(super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    cost: &mut Pips,
) {
    let x = cx.read(f.at as usize + X_AT, 2) as u16;
    add(ab, u8::try_from(x).unwrap_or(u8::MAX), cost);
}

/// The synthetic cost ability of the cost-only frame `f`, its mana cost paid
/// as many times as the scale its payment wrote says (CR 702.24a,
/// `exec::pay::SCALE_AT`); a cost-only frame has no `{X}` of its own.
pub(super) fn cost_only<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    use crate::exec::pay::{SCALE_AT, SCALE_ON, scaled};
    let ab = super::cost_only::ability(cx, f)?;
    let ab = super::source_cost::in_frame(cx, f, ab);
    let s = cx.read(f.at as usize + SCALE_AT, 2) as u16;
    if s & SCALE_ON == 0 {
        return Some(ab);
    }
    scaled(ab, u32::from(s & !SCALE_ON))
}
