//! `gx-core::control::cast::costs`: stage `COSTS`, the alternative cost's
//! non-mana parts (CR 601.2b, 601.2h).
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
//! Cost: `TOTAL` routes a cast here only when the caster took the alternative
//! (`flag::ALT`); every other cast never enters this stage. An alternative
//! with no tap part pays one `flags` test here and no battlefield walk.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Leg, leg};
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{CURSOR, FLAGS, SEAT, abandon, ask, flag, obj, stage};
use crate::act::Acted;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Pre-approved additive reserve byte in `CastFrame` (D-ARCH1 rule 6): `0` =
/// none; `slot + 1` = a tap awaiting a suspended `EventKind::Tap` replacement.
/// The mana window's convoke taps use the same byte in a later stage.
const PENDING: usize = offset_of!(CastFrame, reserve);

/// A candidate's code operand: slot `i` is `i + 16`, as targets are.
const SLOT_BASE: u32 = crate::legal::operand::OBJECT_BASE;

/// The alternative cost's tap leg, when the frame took the alternative and
/// the face offers a tap part (CR 601.2b, 118.9): one `flags` test for an
/// alternative cost whose record has none.
fn tap_leg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<Leg> {
    if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT == 0 {
        return None;
    }
    let prog = cx.env.derive.prog;
    let (card, face) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.face))?;
    let rec = prog.casting(card, face).iter().find(|c| c.alternative())?;
    (rec.alt.kind == leg::TAP_UNTAPPED).then_some(rec.alt)
}

/// The permanent in `si` as a candidate for leg `l` (CR 602.2b, 601.2h): on
/// the battlefield, untapped, not phased out, controlled by `seat`, passing the
/// leg's filter, and not kept untapped by a `class::CANT` tap replacement (CR
/// 101.2, 614.17c). Expects `Chars` and `ReplIndex` pulled.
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
    if z != zone::battlefield(n) || st & (status::TAPPED | status::PHASED_OUT) != 0 {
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
    if e.controller() != seat {
        return None;
    }
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let cand = chars::candidate(prog, &e, obj.to_u32(), &l.filter, r.slots.get(si));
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
fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    l: &Leg,
    mut f: impl FnMut(ObjRef) -> bool,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let check_tap = super::convoke::pull_tap_repl(cx)?;
    let mut walk = super::SlotWalk::empty();
    {
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            walk.insert(si);
        }
    }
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
    let Some(l) = tap_leg(cx, f, o) else {
        return cx.set_pc(f.at, stage::MANA).map(|()| Flow::Continue);
    };
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= l.n {
        return cx.set_pc(f.at, stage::MANA).map(|()| Flow::Continue);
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

/// Stage `COSTS`'s list: one `CHOOSE` per candidate for the next pick
/// (CR 601.2b, 601.2h).
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let o = obj(cx, f);
    let Some(l) = tap_leg(cx, f, o) else {
        return Ok(());
    };
    let picked = cx.read(f.at as usize + CURSOR, 1) as u16;
    if picked >= l.n {
        return Ok(());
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
    let Some(l) = tap_leg(cx, f, o) else {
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
    let check_tap = super::convoke::pull_tap_repl(cx)?;
    let obj = fits(cx, o, seat, &l, usize::from(si), check_tap).ok_or(StepError::OutOfRange)?;
    cx.set(f.at as usize + PENDING, 1, u64::from(si) + 1)?;
    let ev = [Event::tap(0, obj.to_u32())];
    let env = &mut *cx.env;
    let acted = crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &ev, &[], &[])
        .map_err(|e| super::super::replace::step_error(e, f))?;
    match acted {
        Acted::Done { .. } => paid(cx, f, acted),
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
