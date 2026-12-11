//! `gx-core::control::cast::costs`: stage `COSTS`, the alternative cost's
//! non-mana parts (CR 601.2b, 601.2h) and a paid kicker's sacrifice (CR
//! 702.33a, 118.3, `kick_cost`).
//!
//! A face with a [`gx_prog::casting::flag::ALTERNATIVE`] record whose `alt` is
//! a [`leg::TAP_UNTAPPED`] leg taps `n` untapped permanents its caster controls
//! that pass the leg's filter while paying the alternative cost: one `Choose`
//! per pick, each answered by emitting `Tap` at once inside the cast's own undo
//! mark, as `cast::convoke` pays its own taps (CR 601.2h: every part is paid in
//! the order chosen, so a replacement or a "becomes tapped" trigger sees it,
//! D4). When fewer candidates remain than picks are still owed, the cast is
//! abandoned exactly as an unpayable total is (CR 118.6): the undo mark rolls
//! the tap, the spell's move and the frame back.
//!
//! A kicked record's [`leg::SACRIFICE`] leg is paid the same way, one `Choose`
//! per permanent the caster controls that passes its filter, each answered by
//! its `Sacrifice` move at once.
//!
//! Cost: `TOTAL` routes a cast here only when the caster took the alternative
//! (`flag::ALT`, before the mana window) and `PAY` after the mana window for a kick with a
//! sacrifice or a required additional cost (`after_pay`); every other cast never enters this stage. An alternative
//! with no tap part pays one `flags` test here and no battlefield walk.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{ADDL_AT, CURSOR, FLAGS, PLAN, SEAT, abandon, ask, flag, obj, stage};
use crate::act::Acted;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana::{self, Supply};

/// Pre-approved additive reserve byte in `CastFrame` (D-ARCH1 rule 6): `0` =
/// none; `slot + 1` = a tap awaiting a suspended `EventKind::Tap` replacement.
/// The mana window's convoke taps use the same byte in a later stage.
const PENDING: usize = offset_of!(CastFrame, reserve);

/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
const SLOT_BASE: u32 = crate::legal::operand::OBJECT_BASE;

/// The leg this cast pays at stage `COSTS`: the alternative cost's tap part
/// when the frame took the alternative (CR 601.2b, 118.9), else the sacrifice
/// of a kicker the caster paid (CR 702.33a, 118.3). One `flags` test for an
/// alternative cost whose record has no tap part, and for any other cast.
fn cost_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<Leg> {
    let prog = cx.env.derive.prog;
    if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT == 0 {
        let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
        // CR 601.2b, 601.2h, 118.8, 702.81a: else the required additional
        // cost's part or retrace's mandatory discard-a-land leg.
        return super::kick_cost::leg(cx.g, prog, o.slot, addl)
            .or_else(|| super::required_cost::of_slot(cx.g, prog, o.slot, addl))
            .or_else(|| super::origin::retrace::leg(cx.g, o.slot));
    }
    let (card, face) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.face))?;
    let rec = prog.casting(card, face).iter().find(|c| c.alternative())?;
    (rec.alt.kind == leg::TAP_UNTAPPED).then_some(rec.alt)
}

/// The permanent in `si` as a candidate for leg `l` (CR 602.2b, 601.2h): on
/// the battlefield, untapped (a tap leg only), not phased out, controlled by
/// `seat`, passing the leg's filter, and not kept untapped by a `class::CANT`
/// tap replacement (CR 101.2, 614.17c). Expects `Chars` pulled, and
/// `ReplIndex` for a tap leg.
fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    si: usize,
    check_tap: bool,
) -> Option<ObjRef> {
    let (z, st, inc, n) = {
        let r = cx.g.regions();
        let s = r.slots.get(si)?;
        (s.zone, s.status, s.incarnation, r.n)
    };
    let taps = l.kind == leg::TAP_UNTAPPED;
    // CR 701.9a, 118.3: a discard's candidates are the caster's hand, never the
    // spell itself (it has left the hand for the stack as it is cast).
    let discard = l.kind == leg::DISCARD;
    // CR 701.4a: a behold leg takes a permanent its caster controls or a
    // card in their hand, never the spell itself (on the stack, 601.2a).
    let behold = l.kind == spell_legs::BEHOLD;
    let hand = zone::hand(usize::from(seat));
    let from = if discard { hand } else { zone::battlefield(n) };
    let in_hand = z == hand && (discard || behold);
    let itself =
        si == usize::from(o.slot) && !(behold && gx_state::mutant::on("behold-counts-itself"));
    if (z != from && !in_hand)
        || (in_hand && itself)
        || st & status::PHASED_OUT != 0
        || (taps && st & status::TAPPED != 0)
    {
        return None;
    }
    if check_tap && super::convoke::tap_prohibited(cx, si as u16) {
        return None;
    }
    let obj = ObjRef {
        slot: si as u16,
        incarnation: inc,
    };
    let v = cx.d.view();
    let e = chars::get(&v, si)?;
    // A card in a hand has its owner's seat, not a controller.
    if !in_hand && e.controller() != seat {
        return None;
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let mut cand = chars::candidate(prog, &e, obj.to_u32(), &l.filter, r.slots.get(si));
    crate::facts::fill_turn_history(&mut cand, &l.filter, &r, si);
    let fx = FilterCx {
        controller: seat,
        source: o.to_u32(),
        protector: crate::chosen::protector_cx(cx.g, &l.filter, o.to_u32()),
        ..FilterCx::default()
    };
    pf::test(&l.filter, &cand, &fx).then_some(obj)
}

/// Calls `f` with each candidate slot for leg `l`, ascending, until it
/// returns false. Pulls `Chars` once and `ReplIndex` once.
pub(super) fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    mut f: impl FnMut(ObjRef) -> bool,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let check_tap = l.kind == leg::TAP_UNTAPPED && super::convoke::pull_tap_repl(cx)?;
    let mut walk = if l.kind == leg::DISCARD {
        super::SlotWalk::hand(cx.g, seat)
    } else {
        // CR 701.4a: a behold leg also reads the caster's hand.
        let mut w = if l.kind == spell_legs::BEHOLD && !gx_state::mutant::on("cast-behold-no-hand")
        {
            super::SlotWalk::hand(cx.g, seat)
        } else {
            super::SlotWalk::empty()
        };
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            w.insert(si);
        }
        w
    };
    while let Some(si) = walk.pop() {
        if let Some(obj) = fits(cx, o, seat, l, usize::from(si), check_tap)
            && !f(obj)
        {
            return Ok(());
        }
    }
    Ok(())
}

/// Stage `COSTS` (CR 601.2b, 601.2h): pay the alternative cost's tap part, or
/// go on to the mana window. Abandons the cast when fewer candidates remain
/// than picks are owed (CR 118.6).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<Flow, StepError> {
    // An alternative cost's tap part comes before the mana window; a kick's
    // or a required cost's part after it (`after_pay`), so the cast commits.
    let next = if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT != 0 {
        stage::MANA
    } else {
        stage::COMMIT
    };
    let Some(l) = cost_leg(cx, f, o) else {
        return cx.set_pc(f.at, next).map(|()| Flow::Continue);
    };
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= l.n {
        return cx.set_pc(f.at, next).map(|()| Flow::Continue);
    }
    let need = l.n - picked;
    let mut have = 0u16;
    each(cx, o, seat, &l, |_| {
        have = have.saturating_add(1);
        true
    })?;
    if have < need {
        return abandon(cx, f);
    }
    Ok(ask(seat))
}

/// Candidates a tap pick lists past which the mana guard is not applied.
pub(super) const GUARD_MAX: usize = 32;

/// Whether the mana that remains without the permanents in `skip` pays the
/// locked total (CR 601.2g, 601.2h): a permanent tapped as a cost cannot also
/// be tapped for mana. Pulls `SbaCand` for the potential.
fn keeps_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    skip: [Option<u16>; 4],
) -> Result<bool, StepError> {
    let t = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
    super::super::activate::try_potential_into_without(cx, seat, (skip, None), &mut s)?;
    let admit = super::super::admit::admit(cx, f)?;
    Ok(mana::pays(&s, &t, admit))
}

/// Most permanents an alternative cost taps that the mana test follows; a leg
/// that taps more is tested one pick at a time.
pub(super) const TAP_SET_MAX: usize = 4;

/// Whether some set of `k` of `slots`, besides `fixed` when given (itself left
/// out of the choice), makes `pays` hold for the whole set (CR 601.2g, 601.2h):
/// the permanents a cost taps are tapped together, so each test is of the set,
/// not of one tap. The first set that pays ends the search. `k` plus the
/// `fixed` slot is at most [`TAP_SET_MAX`].
pub(super) fn some_set<E>(
    slots: &[u16],
    fixed: Option<u16>,
    k: usize,
    pays: &mut impl FnMut([Option<u16>; TAP_SET_MAX]) -> Result<bool, E>,
) -> Result<bool, E> {
    let mut rest = [0u16; GUARD_MAX];
    let mut m = 0usize;
    for &s in slots.iter().filter(|&&s| Some(s) != fixed) {
        if let Some(x) = rest.get_mut(m) {
            *x = s;
            m += 1;
        }
    }
    if k > m || k + usize::from(fixed.is_some()) > TAP_SET_MAX {
        return Ok(false);
    }
    // `idx` holds the chosen positions of `rest`, ascending: each combination
    // of `k` of the `m` is tried once, in order.
    let mut idx = [0usize; TAP_SET_MAX];
    for (t, x) in idx.iter_mut().enumerate() {
        *x = t;
    }
    loop {
        let mut skip = [None; TAP_SET_MAX];
        let from = usize::from(fixed.is_some());
        for (t, out) in skip.iter_mut().enumerate() {
            *out = if t < from {
                fixed
            } else if t - from < k {
                idx.get(t - from).and_then(|&i| rest.get(i)).copied()
            } else {
                None
            };
        }
        if pays(skip)? {
            return Ok(true);
        }
        let Some(t) = (0..k)
            .rev()
            .find(|&t| idx.get(t).is_some_and(|&x| x + k < m + t))
        else {
            return Ok(false);
        };
        let from = idx.get(t).copied().unwrap_or(0) + 1;
        for (x, v) in idx.iter_mut().skip(t).take(k - t).zip(from..) {
            *x = v;
        }
    }
}

/// Whether the pick list of leg `l` is narrowed to the permanents that leave
/// the mana payable (CR 601.2b, 601.2g, 601.2h): the alternative cost's tap
/// part, paid before the mana window, on a face with no tap-pay part (its
/// convoke or improvise taps join the same pool).
fn guards_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    l: &Leg,
) -> bool {
    l.kind == leg::TAP_UNTAPPED
        && cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT != 0
        && super::convoke::tap_pay_face(cx, f).is_none()
        // The wrong engine (scoped point `AltTapIgnoresMana`) offers every
        // permanent, one that leaves the mana unpayable among them.
        && !gx_state::mutant::on("alt-tap-ignores-mana")
}

/// Stage `COSTS`'s list: one `CHOOSE` per candidate for the next pick
/// (CR 601.2b, 601.2h). An alternative cost's tap part lists only the
/// permanents that leave the total payable when some do, so the caster is
/// never led into a payment the mana window cannot make, abandoned and
/// offered again unchanged (CR 601.2g: mana abilities are activated before
/// costs are paid, in any order the player chooses). With one pick still owed
/// a candidate is offered when the mana without it pays; with more owed, only
/// when some set of the other candidates that completes the picks leaves the
/// mana payable beside it ([`some_set`]; up to [`TAP_SET_MAX`] taps in all, a
/// leg that taps more is tested one pick at a time).
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let o = obj(cx, f);
    let Some(l) = cost_leg(cx, f, o) else {
        return Ok(());
    };
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= l.n {
        return Ok(());
    }
    if guards_mana(cx, f, &l) {
        let mut slots = [0u16; GUARD_MAX];
        let mut n = 0usize;
        let mut over = false;
        each(cx, o, seat, &l, |c| {
            match slots.get_mut(n) {
                Some(x) => *x = c.slot,
                None => over = true,
            }
            n += 1;
            true
        })?;
        if !over {
            cx.pull(ViewId::SbaCand)?;
            let mut keep = [false; GUARD_MAX];
            let mut any = false;
            let owed = usize::from(l.n - picked);
            // The wrong engine (scoped point `AltTapOnePickAtATime`) tests one
            // pick; so does a leg that owes more taps than the search follows.
            let owed = if owed > TAP_SET_MAX || gx_state::mutant::on("alt-tap-one-pick-at-a-time") {
                1
            } else {
                owed
            };
            let all = slots.get(..n).unwrap_or(&[]);
            for (i, &si) in all.iter().enumerate() {
                // The other picks owed must leave the mana payable beside this one.
                let k = some_set(all, Some(si), owed - 1, &mut |skip| {
                    keeps_mana(cx, f, seat, skip)
                })?;
                if let Some(x) = keep.get_mut(i) {
                    *x = k;
                }
                any |= k;
            }
            // None keeps it payable: the cast cannot be paid whichever is
            // tapped, so every candidate stays listed and it is abandoned.
            for (&si, &k) in slots.iter().zip(&keep).take(n) {
                if k || !any {
                    sink.push(code(class::CHOOSE, u32::from(si) + SLOT_BASE));
                }
            }
            return Ok(());
        }
    }
    each(cx, o, seat, &l, |obj| {
        sink.push(code(class::CHOOSE, u32::from(obj.slot) + SLOT_BASE))
    })
}

/// Stage `COSTS`'s answer: validate the pick, emit its `Tap` at once inside
/// the cast's undo mark (CR 601.2h), and count it (CR 118.11: a replaced cost
/// action still pays). A tap whose replacement suspends is counted when the
/// `Replace` frame finishes ([`resumed`]).
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let o = obj(cx, f);
    let Some(l) = cost_leg(cx, f, o) else {
        return Err(StepError::OutOfRange);
    };
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= l.n {
        return Err(StepError::OutOfRange);
    }
    let si = arg_of(action)
        .checked_sub(SLOT_BASE)
        .and_then(|s| u16::try_from(s).ok())
        .ok_or(StepError::OutOfRange)?;
    cx.pull(ViewId::Chars)?;
    let check_tap = l.kind == leg::TAP_UNTAPPED && super::convoke::pull_tap_repl(cx)?;
    let obj = fits(cx, o, seat, &l, usize::from(si), check_tap).ok_or(StepError::OutOfRange)?;
    let (si, obj) = super::required_cost::first_instead(cx, o, seat, &l, (si, obj))?;
    if l.kind == spell_legs::BEHOLD {
        return behold(cx, f, obj);
    }
    cx.set(f.at as usize + PENDING, 1, u64::from(si) + 1)?;
    // CR 701.21a: a sacrifice moves the permanent to its owner's graveyard.
    // CR 701.9a: a discard moves the card from the hand to its owner's graveyard.
    let ev = if matches!(l.kind, leg::SACRIFICE | leg::DISCARD) {
        let owner =
            cx.g.regions()
                .slots
                .get(si as usize)
                .map_or(0, |s| s.owner());
        let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        let cause = if l.kind == leg::DISCARD {
            Cause::Discard
        } else {
            Cause::Sacrifice
        };
        [Event::zone_move(0, obj.to_u32(), to, cause)]
    } else {
        [Event::tap(0, obj.to_u32())]
    };
    let env = &mut *cx.env;
    let acted = crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
        .map_err(|e| super::super::replace::step_error(e, f))?;
    match acted {
        Acted::Done { .. } => paid(cx, f, acted),
        Acted::Suspended { .. } => Ok(()),
    }
}

/// CR 701.4a, 701.20a: a beheld card in hand is revealed to every player; a
/// beheld permanent is only chosen. Either way the pick counts.
fn behold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    obj: ObjRef,
) -> Result<(), StepError> {
    let n = cx.g.regions().n;
    let on_bf =
        cx.g.regions()
            .slots
            .get(usize::from(obj.slot))
            .is_some_and(|s| s.zone == zone::battlefield(n));
    if !on_bf {
        let ev = [Event::new(gx_state::event::EventKind::Reveal, 0)
            .with_a(obj.to_u32())
            .with_b((1u32 << n) - 1)];
        let env = &mut *cx.env;
        crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
            .map_err(|e| super::super::replace::step_error(e, f))?;
    }
    let picked = cx.read(f.at as usize + CURSOR, 1);
    cx.set(f.at as usize + CURSOR, 1, picked.saturating_add(1))
}

/// Finishes a suspended tap after its `Replace` frame pops (CR 118.11,
/// 614.1): clears the pending slot and counts the pick when the tap happened
/// or a replacement dropped it, exactly as [`answer`] decides for a tap
/// dropped without a choice.
pub(crate) fn resumed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    acted: Acted,
) -> Result<(), StepError> {
    if cx.read(f.at as usize + PENDING, 1) == 0 {
        return Ok(());
    }
    paid(cx, f, acted)
}

/// Clears the pending byte and counts the pick when the tap happened or a
/// replacement dropped it (CR 118.11).
fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    acted: Acted,
) -> Result<(), StepError> {
    cx.set(f.at as usize + PENDING, 1, 0)?;
    if let Acted::Done {
        emitted, result, ..
    } = acted
        && (emitted > 0 || result & crate::replace::result::SKIPPED != 0)
    {
        let picked = cx.read(f.at as usize + CURSOR, 1);
        return cx.set(f.at as usize + CURSOR, 1, picked.saturating_add(1));
    }
    Ok(())
}

/// How many permanents `seat` controls that may pay the sacrifice leg `l` for
/// the spell `o` (CR 702.33a, 118.3): the spell is on the stack, so it is
/// never one of them. Pulls `Chars`.
pub(super) fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
) -> Result<u16, StepError> {
    let mut have = 0u16;
    each(cx, o, seat, l, |_| {
        have = have.saturating_add(1);
        have < l.n
    })?;
    Ok(have)
}

/// After stage `PAY` (CR 601.2g, 601.2h): a cast with a kick's sacrifice or
/// a required additional sacrifice or discard pays it now, at `COSTS`, its
/// picks counted from zero; every other cast commits. Mana abilities are
/// activated before costs are paid and the total is paid in any order, so
/// paying the mana first lets a land tapped for mana be the one sacrificed
/// (a cost that sacrificed it first could leave the mana unpayable and the
/// cast abandoned every time it is tried, a loop of the same decisions).
pub(super) fn after_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<Flow, StepError> {
    let alt = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT != 0;
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    let prog = cx.env.derive.prog;
    // One flags test and one `addl` test for a cast with neither part.
    let owed = !alt
        && ((addl != 0 && super::kick_cost::leg(cx.g, prog, o.slot, addl).is_some())
            || (cx.env.has_casting
                && (super::required_cost::of_slot(cx.g, prog, o.slot, addl).is_some()
                    || super::origin::retrace::leg(cx.g, o.slot).is_some())));
    // The wrong engine (scoped point `CostLegSkippedAfterMana`) commits
    // without paying the leg.
    if owed && !gx_state::mutant::on("cost-leg-skipped-after-mana") {
        cx.set(f.at as usize + CURSOR, 1, 0)?;
        return cx.set_pc(f.at, stage::COSTS).map(|()| Flow::Continue);
    }
    cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue)
}
