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
use super::{ADDL_AT, CURSOR, FLAGS, SEAT, abandon, ask, flag, obj, stage};
use crate::act::Acted;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana::{self, Supply};

/// Pre-approved additive reserve byte in `CastFrame` (D-ARCH1 rule 6): `0` =
/// none; `slot + 1` = a tap awaiting a suspended `EventKind::Tap` replacement.
/// The mana window's convoke taps (bit 0) and stuck answer (bit 7) share the
/// byte in a later stage; this stage reads it whole, and it is clear here.
const PENDING: usize = offset_of!(CastFrame, reserve);

/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
const SLOT_BASE: u32 = crate::legal::operand::OBJECT_BASE;

/// Whether `kind` is a non-mana leg an alternative cost pays at stage `COSTS`
/// (CR 118.3, 118.9, 601.2b, 601.2h).
const fn alt_leg_kind(kind: u8) -> bool {
    matches!(
        kind,
        leg::TAP_UNTAPPED
            | leg::SACRIFICE
            | leg::DISCARD
            | leg::LIFE
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::REVEAL_HAND
    )
}

/// The alternative cost's non-mana leg of the spell in `slot`, if any.
fn alt_leg<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Leg> {
    let (card, face) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))?;
    let rec = prog.casting(card, face).iter().find(|c| c.alternative())?;
    alt_leg_kind(rec.alt.kind).then_some(rec.alt)
}

/// Whether the spell in `slot` has an alternative-cost tap leg that must be
/// paid before the mana window (CR 601.2g, 601.2h).
pub(super) fn pre_mana_alt<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> bool {
    alt_leg(g, prog, slot).is_some_and(|l| l.kind == leg::TAP_UNTAPPED)
}

/// The non-mana leg of the flashback permission the spell in `slot` was cast
/// with (CR 702.34a, 118.3, 601.2h); `None` for any other cast or a flashback
/// of mana only.
fn flashback_leg<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Leg> {
    let (card, face, as_) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face, s.cast_as))?;
    if as_ != super::origin::FLASHBACK || gx_state::mutant::on("flashback-life-not-paid") {
        return None;
    }
    let rec = prog.casting(card, face).iter().find(|c| c.flashback())?;
    alt_leg_kind(rec.alt.kind).then_some(rec.alt)
}

/// The leg this cast pays at stage `COSTS`: the alternative cost's non-mana
/// part when the frame took the alternative (CR 601.2b, 118.9), else the
/// sacrifice of a kicker the caster paid (CR 702.33a, 118.3) or a required
/// additional cost / retrace discard leg.
pub(super) fn cost_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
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
            .or_else(|| flashback_leg(cx.g, prog, o.slot))
            .or_else(|| super::required_cost::of_slot(cx.g, prog, o.slot, addl))
            .map(|l| super::x_leg::resolve(cx, f, l))
            .or_else(|| super::origin::retrace::leg(cx.g, o.slot))
            .or_else(|| super::origin::jumpstart::leg(cx.g, o.slot))
            .or_else(|| super::origin::escape::leg(cx.g, prog, o.slot));
    }
    alt_leg(cx.g, prog, o.slot)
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
    if super::behold_leg::auto_leg(l.kind) {
        return None;
    }
    let (z, st, inc, n) = {
        let r = cx.g.regions();
        let s = r.slots.get(si)?;
        (s.zone, s.status, s.incarnation, r.n)
    };
    let taps = l.kind == leg::TAP_UNTAPPED;
    // CR 701.9a, 118.3, 406.2: a discard or exile-from-hand leg draws from the
    // caster's hand, never the spell itself (it leaves the hand for the stack).
    let hand_only = matches!(l.kind, leg::DISCARD | spell_legs::EXILE_FROM_HAND);
    // CR 118.3, 400.3, 406.2: graveyard move legs draw from the caster's graveyard.
    let yard_only = matches!(
        l.kind,
        spell_legs::EXILE_FROM_GRAVEYARD | spell_legs::RETURN_FROM_GRAVEYARD
    );
    // CR 701.4a: a behold leg takes a permanent its caster controls or a
    // card in their hand, never the spell itself (on the stack, 601.2a).
    let behold = l.kind == spell_legs::BEHOLD;
    let hand = zone::hand(usize::from(seat));
    let yard = zone::graveyard(usize::from(seat));
    let from = if hand_only {
        hand
    } else if yard_only {
        yard
    } else {
        zone::battlefield(n)
    };
    let non_bf = (z == hand && (hand_only || behold))
        || (z == yard && (yard_only || l.kind == spell_legs::FORAGE));
    // Wrong engines (points `behold-counts-itself`, `escape-counts-itself`): the
    // spell itself is a candidate for a behold leg, or for escape's exile leg.
    let itself = si == usize::from(o.slot)
        && !(behold && gx_state::mutant::on("behold-counts-itself"))
        && !(yard_only && gx_state::mutant::on("escape-counts-itself"));
    if (z != from && !non_bf)
        || (non_bf && itself)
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
    // A card in a hand or graveyard has its owner's seat, not a controller.
    if !non_bf && e.controller() != seat {
        return None;
    }
    // CR 701.61a: a graveyard card of a forage is any card; the filter is the Food's.
    if non_bf && l.kind == spell_legs::FORAGE {
        return Some(obj);
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let mut cand = chars::candidate(prog, &e, obj.to_u32(), &l.filter, r.slots.get(si));
    crate::facts::fill_turn_history(&mut cand, &l.filter, &r, si);
    let mut fx = FilterCx {
        controller: seat,
        source: o.to_u32(),
        protector: crate::chosen::protector_cx(cx.g, &l.filter, o.to_u32()),
        x: super::cost_x::read(cx, &l.filter),
        ..FilterCx::default()
    };
    crate::chosen::fill_resolving(cx.g, &l.filter, &mut fx, 0);
    // CR 508.1b, 509.1h: whom it attacks and who blocks it.
    let r = cx.g.regions();
    cand.defender = crate::control::combat::defender_code(&r, &v, si, seat, &l.filter);
    cand.blocked_by = crate::control::combat::blocked_by_bits(&r, &l.filter, obj.to_u32(), &fx, 0);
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
    if super::behold_leg::auto_leg(l.kind) {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let check_tap = l.kind == leg::TAP_UNTAPPED && super::convoke::pull_tap_repl(cx)?;
    let mut walk = if matches!(l.kind, leg::DISCARD | spell_legs::EXILE_FROM_HAND) {
        super::SlotWalk::hand(cx.g, seat)
    } else if matches!(
        l.kind,
        spell_legs::EXILE_FROM_GRAVEYARD | spell_legs::RETURN_FROM_GRAVEYARD
    ) {
        let mut w = super::SlotWalk::empty();
        let r = cx.g.regions();
        let gy = zone::graveyard(usize::from(seat));
        for &si in zone::segment(r.order, r.zones, r.index, gy) {
            w.insert(si);
        }
        w
    } else {
        // CR 701.4a: a behold leg also reads the caster's hand.
        let mut w = if l.kind == spell_legs::BEHOLD && !gx_state::mutant::on("cast-behold-no-hand")
        {
            super::SlotWalk::hand(cx.g, seat)
        } else {
            super::SlotWalk::empty()
        };
        super::forage_leg::seed(cx.g, seat, l, &mut w);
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

/// Stage `COSTS` (CR 601.2b, 601.2h): pay the cast's non-mana leg, or move
/// on to the next stage (`MANA` after a pre-mana alternative tap leg, else
/// `COMMIT`). Abandons the cast when the leg cannot be paid (CR 118.6).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let alt = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT != 0;
    let Some(l) = cost_leg(cx, f, o) else {
        let next = if alt { stage::MANA } else { stage::COMMIT };
        return cx.set_pc(f.at, next).map(|()| Flow::Continue);
    };
    // Tap legs (alternative or required additional) run before the mana window;
    // every other leg (post-mana alt legs, kick sacrifices, required costs) commits.
    let next = if l.kind == leg::TAP_UNTAPPED {
        stage::MANA
    } else {
        stage::COMMIT
    };
    if l.kind == leg::LIFE {
        return pay_life(cx, f, o, seat, l.n, next);
    }
    if l.kind == spell_legs::REVEAL_HAND {
        return super::behold_leg::reveal_hand(cx, f, seat, next);
    }
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    let owes = super::blight_leg::owed(&l);
    if picked >= owes {
        return cx.set_pc(f.at, next).map(|()| Flow::Continue);
    }
    let l = super::forage_leg::narrow(l, picked);
    if count(cx, o, seat, &l)? < owes - picked {
        return abandon(cx, f);
    }
    Ok(ask(seat))
}

/// Pays a [`leg::LIFE`] cost leg (CR 119.4, 119.8, 601.2h) with
/// no object choice: `CURSOR` 0 = unpaid, 1 = paid (after a resumed
/// replacement), 2 = dropped by a replacement (unpayable, abandon).
fn pay_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
    n: u16,
    next: u16,
) -> Result<Flow, StepError> {
    match cx.read(f.at as usize + CURSOR, 1) {
        1 => return cx.set_pc(f.at, next).map(|()| Flow::Continue),
        2 => return abandon(cx, f),
        _ => {}
    }
    if !super::super::pay::can_pay_life(cx, seat, i32::from(n)) {
        return abandon(cx, f);
    }
    if n == 0 {
        return cx.set_pc(f.at, next).map(|()| Flow::Continue);
    }
    cx.set(f.at as usize + PENDING, 1, 1)?;
    let ev = [Event::lose_life(0, seat, u32::from(n), o.to_u32())];
    let env = &mut *cx.env;
    let acted = crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
        .map_err(|e| super::super::replace::step_error(e, f))?;
    match acted {
        Acted::Done {
            emitted, result, ..
        } => {
            cx.set(f.at as usize + PENDING, 1, 0)?;
            if emitted > 0 && result & crate::replace::result::SKIPPED == 0 {
                cx.set_pc(f.at, next).map(|()| Flow::Continue)
            } else {
                abandon(cx, f)
            }
        }
        Acted::Suspended { .. } => Ok(Flow::Continue),
    }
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
    let t = cx.read_plan(f.at as usize);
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
) -> Result<bool, StepError> {
    Ok(l.kind == leg::TAP_UNTAPPED
        && super::convoke::tap_pay_face(cx, f)?.is_none()
        // The wrong engine (scoped point `AltTapIgnoresMana`) offers every
        // permanent, one that leaves the mana unpayable among them.
        && !gx_state::mutant::on("alt-tap-ignores-mana"))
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
    if super::behold_leg::auto_leg(l.kind) {
        return Ok(());
    }
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= super::blight_leg::owed(&l) {
        return Ok(());
    }
    let l = super::forage_leg::offer(cx, (o, seat), l, picked)?;
    if guards_mana(cx, f, &l)? {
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
    if super::behold_leg::auto_leg(l.kind) {
        return Err(StepError::OutOfRange);
    }
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= super::blight_leg::owed(&l) {
        return Err(StepError::OutOfRange);
    }
    let full = l;
    let l = super::forage_leg::offer(cx, (o, seat), l, picked)?;
    let si = arg_of(action)
        .checked_sub(SLOT_BASE)
        .and_then(|s| u16::try_from(s).ok())
        .ok_or(StepError::OutOfRange)?;
    cx.pull(ViewId::Chars)?;
    let check_tap = l.kind == leg::TAP_UNTAPPED && super::convoke::pull_tap_repl(cx)?;
    let obj = fits(cx, o, seat, &l, usize::from(si), check_tap).ok_or(StepError::OutOfRange)?;
    let (si, obj) = super::required_cost::first_instead(cx, o, seat, &l, (si, obj))?;
    if l.kind == spell_legs::BEHOLD {
        return super::behold_leg::behold(cx, f, obj);
    }
    cx.set(f.at as usize + PENDING, 1, u64::from(si) + 1)?;
    let food = super::forage_leg::is_food(cx, &full, obj);
    let (owner, n) = {
        let r = cx.g.regions();
        (r.slots.get(si as usize).map_or(0, |s| s.owner()), r.n)
    };
    let ev = match l.kind {
        // CR 701.21a, 701.9a: sacrifice or discard moves to owner's graveyard.
        leg::SACRIFICE | leg::DISCARD => {
            let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
            let cause = if l.kind == leg::DISCARD {
                Cause::Discard
            } else {
                Cause::Sacrifice
            };
            [Event::zone_move(0, obj.to_u32(), to, cause)]
        }
        // CR 118.3, 400.3: bounce permanent or return graveyard card to owner's hand.
        leg::MOVE | spell_legs::RETURN_FROM_GRAVEYARD => {
            let to = pack_dest(zone::hand(usize::from(owner)), Pos::Top);
            [Event::zone_move(0, obj.to_u32(), to, Cause::Cost)]
        }
        // CR 118.3, 406.2: exile permanent or card from hand or graveyard.
        leg::MOVE_EXILE | spell_legs::EXILE_FROM_HAND | spell_legs::EXILE_FROM_GRAVEYARD => {
            let to = pack_dest(zone::exile(n), Pos::Top);
            [Event::zone_move(0, obj.to_u32(), to, Cause::Exile)]
        }
        spell_legs::BLIGHT => [super::blight_leg::event(&l, obj)],
        spell_legs::FORAGE => [super::forage_leg::event(cx, obj, owner)],
        _ => [Event::tap(0, obj.to_u32())],
    };
    super::paid_cost::record(cx, o, seat, &l, usize::from(si))?;
    let env = &mut *cx.env;
    let acted = crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
        .map_err(|e| super::super::replace::step_error(e, f))?;
    match acted {
        Acted::Done { .. } => {
            super::cost_link::write(cx, o, usize::from(si))?;
            paid(cx, f, acted)?;
            super::forage_leg::ends(cx, f, &full, food)
        }
        Acted::Suspended { .. } => Ok(()),
    }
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
    let o = obj(cx, f);
    if cost_leg(cx, f, o).is_some_and(|l| l.kind == leg::LIFE) {
        cx.set(f.at as usize + PENDING, 1, 0)?;
        let ok = matches!(
            acted,
            Acted::Done { emitted, result, .. }
                if emitted > 0 && result & crate::replace::result::SKIPPED == 0
        );
        return cx.set(f.at as usize + CURSOR, 1, if ok { 1 } else { 2 });
    }
    if matches!(acted, Acted::Done { .. }) {
        let slot = cx.read(f.at as usize + PENDING, 1) as usize - 1;
        super::cost_link::write(cx, o, slot)?;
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
    if l.kind == spell_legs::FORAGE {
        return super::forage_leg::count(cx, o, seat, l);
    }
    let mut have = 0u16;
    each(cx, o, seat, l, |_| {
        have = have.saturating_add(1);
        have < super::blight_leg::owed(l)
    })?;
    Ok(have)
}

/// Whether the cast in frame `f` has a flashback or required additional
/// [`leg::TAP_UNTAPPED`] leg to pay before the mana window (CR 601.2b, 601.2g,
/// 601.2h): tapping before `MANA` keeps tapped permanents from also being
/// tapped for mana.
#[inline(never)]
pub(super) fn pre_mana_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let addl = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    let prog = cx.env.derive.prog;
    flashback_leg(cx.g, prog, o.slot).is_some_and(|l| l.kind == leg::TAP_UNTAPPED)
        || (addl != 0
            && super::kick_cost::leg(cx.g, prog, o.slot, addl)
                .is_some_and(|l| l.kind == leg::TAP_UNTAPPED))
        || super::required_cost::of_slot(cx.g, prog, o.slot, addl)
            .is_some_and(|l| l.kind == leg::TAP_UNTAPPED)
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
    let owed = if alt {
        cx.env.has_casting
            && alt_leg(cx.g, prog, o.slot).is_some_and(|l| l.kind != leg::TAP_UNTAPPED)
    } else {
        (addl != 0
            && super::kick_cost::leg(cx.g, prog, o.slot, addl)
                .is_some_and(|l| l.kind != leg::TAP_UNTAPPED))
            || (cx.env.has_casting
                && (super::required_cost::of_slot(cx.g, prog, o.slot, addl)
                    .is_some_and(|l| l.kind != leg::TAP_UNTAPPED)
                    || super::origin::retrace::leg(cx.g, o.slot).is_some()
                    || super::origin::jumpstart::leg(cx.g, o.slot).is_some()
                    || super::origin::escape::leg(cx.g, prog, o.slot).is_some()
                    || flashback_leg(cx.g, prog, o.slot)
                        .is_some_and(|l| l.kind != leg::TAP_UNTAPPED)))
    };
    // The wrong engine (scoped point `CostLegSkippedAfterMana`) commits
    // without paying the leg.
    if owed && !gx_state::mutant::on("cost-leg-skipped-after-mana") {
        cx.set(f.at as usize + CURSOR, 1, 0)?;
        return cx.set_pc(f.at, stage::COSTS).map(|()| Flow::Continue);
    }
    cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue)
}
