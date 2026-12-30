//! `gx-core::control::cast::origin::harmonize`: the creature a cast with
//! harmonize may tap to cost less (CR 702.180a, 702.180b, 601.2f).
//!
//! The way to cast is flashback's: from the owner's graveyard, for the record's
//! mana, exiled as it leaves the stack. What is its own is the tap of up to one
//! untapped creature, whose power comes off the generic mana of the total. The
//! caster says which at the start of stage `TOTAL` ([`asks`]), once targets are
//! chosen and before the total is locked. The creature is a `marks::link::TAP_PAID`
//! row of the spell, the one an improvise tap leaves; [`reduction`] reads it, for
//! the total and for a listing alike, so no part of the choice is stored in the
//! frame. Once the total is locked, from the power the creature has untapped, it
//! is tapped ([`pay`]), before the mana window: promised to the cost, it could
//! make no mana by a tap anyway, and the window gives it up to no mana ability
//! (CR 601.2g, 601.2h; [`super::super::convoke::spent`]).
//! The cursor, which no target uses any more, says that the question was
//! answered ([`ASKED`]).
//!
//! A creature is offered only when the cast can be paid with it tapped, and no
//! creature only when it can be paid without. Both are found by doing it and
//! taking it back (`control::real`).
//!
//! Cost: one byte compare for a cast that is not flashback's kind; a listing
//! tries the creatures only when the plain cost is not payable.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::spell::{GENERIC, Pips, Spell};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::costmods::by_x::XTop;
use super::super::costmods::taxed::Set;
use super::super::{
    CURSOR, SEAT, SLOT_BASE, Way, convoke, obj, on_stack, price, reserve, stage, total,
};
use super::given::costed::How;
use super::{FLASHBACK, Listing, printed_testable};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, pay as window, real};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::marks::link::{TAP_PAID, tag};

/// The cursor of a frame at stage `TOTAL` whose caster has said which creature
/// it taps, or none.
const ASKED: u64 = 0xFF;

/// Whether face `face` of `card` has harmonize now.
fn record(prog: &dyn Program, (card, face): (u16, u8)) -> bool {
    chars::casting_active(prog, card, face).any(gx_prog::casting::Casting::harmonize)
}

/// Whether the spell of frame `f` was cast with harmonize.
#[inline]
pub(in crate::control::cast) fn cast_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let o = obj(cx, f);
    let s = cx.g.regions().slots.get(usize::from(o.slot)).copied();
    s.is_some_and(|s| s.cast_as == FLASHBACK && record(cx.env.derive.prog, (s.card, s.face)))
        || price::how(cx, f.at.into()) == Some(How::Harmonize)
}

/// Whether the spell or the graveyard card in `slot` is cast, or asked about, with a harmonize it was given.
pub(super) fn given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    if !crate::control::player_rules::can_give(cx.env.derive.prog) {
        return false;
    }
    let r = cx.g.regions();
    let zone = r.slots.get(usize::from(slot)).map(|s| (s.zone, s.owner()));
    zone.is_some_and(|(z, seat)| z == zone::graveyard(usize::from(seat)))
        || price::how_in(cx.g, slot) == Some(How::Harmonize)
}

/// The object now in `slot`.
fn at<G: GameStore>(g: &mut G, slot: u16) -> Option<ObjRef> {
    let s = g.regions().slots.get(usize::from(slot))?;
    Some(ObjRef {
        slot,
        incarnation: s.incarnation,
    })
}

/// The creature chosen for the spell or card `o`, if any: the one its row names.
fn chosen<G: GameStore>(g: &mut G, o: ObjRef) -> Option<u16> {
    let r = g.regions();
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|l| l.owner == o.to_u32() && l.link == TAP_PAID)
        .map(|l| l.value & 0x0FFF)
}

/// The card in `slot` as the owner of a tap row (`convoke::spent::has`), 0 when no creature is
/// chosen for it: what the payment judge keeps from its mana abilities (CR 601.2g, 601.2h).
pub(in crate::control::cast) fn given_up<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u32 {
    let o = at(cx.g, slot).filter(|&o| chosen(cx.g, o).is_some());
    o.map_or(0, ObjRef::to_u32)
}

/// What the creature chosen for the spell or card in `slot` takes off its
/// generic mana, added to `red` (CR 702.180a, 601.2f, 118.7a).
#[cold]
#[inline(never)]
pub(super) fn reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    red: &mut Pips,
) -> Result<(), StepError> {
    let Some(si) = at(cx.g, slot).and_then(|o| chosen(cx.g, o)) else {
        return Ok(());
    };
    cx.pull(ViewId::Chars)?;
    let power = chars::power(&cx.d.view(), usize::from(si)).unwrap_or(0);
    // Engine point (wrong): the creature is tapped and nothing is taken off.
    if gx_state::mutant::on("harmonize-tap-reduces-nothing") {
        return Ok(());
    }
    if let Some(g) = red.get_mut(GENERIC) {
        *g = g.saturating_add(u8::try_from(power.max(0)).unwrap_or(u8::MAX));
    }
    Ok(())
}

/// Whether `seat` can tap the permanent in `slot` for harmonize: an untapped
/// creature it controls that no rule keeps from tapping (CR 702.180a, 101.2).
fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    check: bool,
) -> bool {
    const CREATURE: u16 = 1 << 3;
    let r = cx.g.regions();
    let up = r.slots.get(usize::from(slot)).is_some_and(|s| {
        s.zone == zone::battlefield(r.n) && s.status & (status::TAPPED | status::PHASED_OUT) == 0
    });
    up && chars::get(&cx.d.view(), usize::from(slot))
        .is_some_and(|e| e.controller() == seat && chars::types(&e) & CREATURE != 0)
        && !(check && convoke::tap_prohibited(cx, slot))
}

/// The first creature from slot `from` on that `seat` can tap.
fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    from: u16,
) -> Result<Option<u16>, StepError> {
    cx.pull(ViewId::Chars)?;
    let check = convoke::pull_tap_repl(cx)?;
    let n = cx.g.regions().slots.len() as u16;
    Ok((from..n).find(|&s| fits(cx, seat, s, check)))
}

/// Names the creature in `slot` as the one tapped for the spell or card `o`.
fn choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    slot: u16,
) -> Result<(), StepError> {
    let c = at(cx.g, slot).ok_or(StepError::OutOfRange)?.to_u32();
    let b = cx.batch()?;
    let row = Event::new(K::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(TAP_PAID) | u32::from(tag(c)) << 16)
        .with_cause(gx_state::event::emit::LINK_BY_VALUE);
    cx.emit_with(&row, &[]).map(|_| ())
}

/// Taps the creature in `slot`, a cost: a tap that is replaced still pays it (CR 118.11).
fn tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<(), StepError> {
    let c = at(cx.g, slot).ok_or(StepError::OutOfRange)?.to_u32();
    crate::control::step::act_cost(cx, Event::tap(0, c), None)
        .map(|_| ())
        .map_err(|e| crate::control::errmap::act_error(e, StepError::OutOfRange))
}

/// Taps the creature chosen for the cast in frame `f`, whose total is locked now
/// and whose next stage is written: the frame may wait under a replacement.
pub(in crate::control::cast) fn pay<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    if !cx.env.has_casting || !cast_with(cx, f) {
        return Ok(());
    }
    let o = obj(cx, f);
    let Some(slot) = chosen(cx.g, o) else {
        return Ok(());
    };
    reserve::set_tap_paid(cx, f)?;
    tap(cx, slot)
}

/// Whether the cast in frame `f` can be paid once the creature in `slot`, or
/// none, is tapped for it (CR 601.2g, 601.2h): the window it would open is asked.
fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: Option<u16>,
) -> Result<bool, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    real::within(cx, |cx| {
        let o = obj(cx, f);
        if let Some(c) = slot {
            choose(cx, o, c)?;
        }
        let s = cx.g.regions().slots.get(usize::from(o.slot)).copied();
        let s = s.ok_or(StepError::OutOfRange)?;
        let spell = cx.env.derive.prog.spell(s.card, s.face);
        let spell = spell.ok_or(StepError::OutOfRange)?;
        let Some(t) = total::locked(cx, f, o, &spell, &[0; 8])? else {
            return Ok(false);
        };
        total::lock(cx, f, o, t)?;
        cx.set_pc(f.at, stage::MANA)?;
        pay(cx, f)?;
        let f = cx.frame(f.at).ok_or(StepError::OutOfRange)?;
        Ok(match window::open(cx, f, seat)? {
            Flow::Decide(_) => !reserve::stuck_bit(cx, f),
            _ => {
                cx.frame(f.at).is_none_or(|f| f.pc != stage::PAY) || window::pool_pays(cx, f, seat)?
            }
        })
    })
}

/// The candidates of a target decision of the cast in frame `f` that it can't pay for with any
/// creature tapped for it, nor with none (`costmods::taxed::refused`, CR 601.2c, 601.2f). `ask`
/// says which those are as the board is, all of them or, told `false`, no set that leaves none.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    done: bool,
    ask: impl Fn(&mut Ctx<'_, '_, J, L, G, C>, bool) -> Result<Option<Set>, StepError>,
) -> Result<Option<Set>, StepError> {
    const NONE: Set = [0; crate::control::activate::SLOT_WORDS];
    let Some(bare) = ask(cx, true)? else {
        return Ok(None);
    };
    // Engine point (CR 702.180a): wrong, no creature is counted at the target decision.
    if gx_state::mutant::on("harmonize-target-ignores-tap") {
        return ask(cx, done);
    }
    let (seat, o) = (cx.read(f.at as usize + SEAT, 1) as u8, obj(cx, f));
    let (mut out, mut from) = (bare, 0);
    while let Some(s) = next(cx, seat, from)? {
        from = s + 1;
        let with = real::within(cx, |cx| {
            choose(cx, o, s)?;
            tap(cx, s)?;
            ask(cx, true)
        })?;
        let with = with.unwrap_or(NONE);
        out.iter_mut().zip(with).for_each(|(w, n)| *w &= n);
    }
    let all = !done && out == bare && ask(cx, false)?.is_none();
    Ok((out != NONE && !all).then_some(out))
}

/// `bare`, each X the caster of frame `f` can pay for with no creature tapped, and each that `ask` says it
/// can pay for with one tapped for the spell: X is announced first, and the creature's power comes off
/// its mana too (CR 107.3a, 601.2b, 601.2f, 702.180a).
pub(in crate::control::cast) fn x_top<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    bare: XTop,
    ask: impl Fn(&mut Ctx<'_, '_, J, L, G, C>) -> Result<XTop, StepError>,
) -> Result<XTop, StepError> {
    // Engine point (CR 702.180a, wrong): no creature is counted as X is announced.
    if gx_state::mutant::on("harmonize-x-ignores-tap") {
        return Ok(bare);
    }
    with_each(cx, f, bare, ask, XTop::or)
}

/// `bare` joined by `or` with what `ask` says once each creature that could be is tapped for the spell of
/// frame `f`, one at a time; `bare` alone where the spell is not cast with harmonize. What is announced before
/// the creature is named, X, kicker and the symbols of the cost, asks this: the creature's power comes off the
/// whole total (CR 118.8, 601.2b, 601.2f, 702.180a).
pub(in crate::control::cast) fn with_each<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    T,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    bare: T,
    ask: impl Fn(&mut Ctx<'_, '_, J, L, G, C>) -> Result<T, StepError>,
    or: impl Fn(T, T) -> T,
) -> Result<T, StepError> {
    if !cx.env.has_casting || !cast_with(cx, f) {
        return Ok(bare);
    }
    let (seat, o) = (cx.read(f.at as usize + SEAT, 1) as u8, obj(cx, f));
    let (mut top, mut from) = (bare, 0);
    while let Some(s) = next(cx, seat, from)? {
        from = s + 1;
        let with = real::within(cx, |cx| {
            choose(cx, o, s)?;
            tap(cx, s)?;
            ask(cx)
        })?;
        top = or(top, with);
    }
    Ok(top)
}

/// Whether the caster of frame `f`, at stage `TOTAL`, is still to say which
/// creature it taps: there is one it can pay with.
#[inline]
pub(in crate::control::cast) fn asks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    if !cx.env.has_casting || !cast_with(cx, f) {
        return Ok(false);
    }
    asks_slow(cx, f)
}

#[cold]
#[inline(never)]
fn asks_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    if cx.read(f.at as usize + CURSOR, 1) == ASKED {
        return Ok(false);
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let mut from = 0;
    while let Some(s) = next(cx, seat, from)? {
        if payable(cx, f, Some(s))? {
            return Ok(true);
        }
        from = s + 1;
    }
    Ok(false)
}

/// The question's list: each creature the cast can be paid with, then `DONE` for
/// none when it can be paid so (CR 702.180b).
pub(in crate::control::cast) fn list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let mut from = 0;
    while let Some(s) = next(cx, seat, from)? {
        if payable(cx, f, Some(s))? && !sink.push(code(class::CHOOSE, u32::from(s) + SLOT_BASE)) {
            return Ok(());
        }
        from = s + 1;
    }
    if payable(cx, f, None)? {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// Answers it: the creature is named, and the total is locked next.
pub(in crate::control::cast) fn answer<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let pick = match class_of(action) {
        class::DONE => None,
        class::CHOOSE => {
            let s = arg_of(action)
                .checked_sub(SLOT_BASE)
                .and_then(|s| u16::try_from(s).ok())
                .ok_or(StepError::OutOfRange)?;
            if next(cx, seat, s)? != Some(s) {
                return Err(StepError::OutOfRange);
            }
            Some(s)
        }
        _ => return Err(StepError::OutOfRange),
    };
    if !payable(cx, f, pick)? {
        return Err(StepError::OutOfRange);
    }
    cx.set(f.at as usize + CURSOR, 1, ASKED)?;
    let o = obj(cx, f);
    pick.map_or(Ok(()), |s| choose(cx, o, s))
}

/// Whether the graveyard card `(slot, card)` can be cast with one creature
/// tapped for it, its record's cost already in `spell` (CR 702.180a, 601.3).
#[cold]
#[inline(never)]
pub(super) fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    ((nibble, mode), printed): ((u8, u8), bool),
) -> Result<bool, StepError> {
    let o = at(cx.g, slot).ok_or(StepError::OutOfRange)?;
    let mut from = 0;
    while let Some(s) = next(cx, seat, from)? {
        from = s + 1;
        // CR 601.2a, 601.2f: the power it has with the card on the stack.
        let up = on_stack::with(cx, (slot, seat, face), |cx| {
            cx.pull(ViewId::Chars)?;
            Ok::<_, StepError>(chars::power(&cx.d.view(), usize::from(s)).unwrap_or(0))
        })?;
        let up = up.unwrap_or(Ok(0))?;
        if up <= 0 {
            continue;
        }
        let ok = real::within(cx, |cx| {
            choose(cx, o, s)?;
            tap(cx, s)?;
            // Not the power it has now, tapped (CR 601.2f comes before 601.2h).
            cx.pull(ViewId::Chars)?;
            let down = chars::power(&cx.d.view(), usize::from(s))
                .unwrap_or(0)
                .max(0);
            let mut spell = *spell;
            if let Some(g) = spell.cost.get_mut(GENERIC) {
                let n = i32::from(*g) + i32::from(down) - i32::from(up);
                *g = u8::try_from(n.max(0)).unwrap_or(u8::MAX);
            }
            let mut memo = Listing::<MODS, FLEX>::new();
            memo.way = Some(Way::Yard(nibble, mode));
            // CR 601.2g, 601.2h: no mana ability gives the creature up, as none does in the window.
            let mut kept = [0u32; crate::control::activate::SLOT_WORDS];
            if let Some(w) = kept.get_mut(usize::from(s) / 32) {
                *w |= 1 << (s % 32);
            }
            // Engine point (CR 601.2h): wrong, the creature tapped is still given up for mana.
            if !gx_state::mutant::on("harmonize-tap-makes-mana") {
                memo.reserve(slot, kept, 1);
            }
            printed_testable(cx, seat, (slot, card), &spell, &mut memo, printed, face)
        })?;
        if ok {
            return Ok(true);
        }
    }
    Ok(false)
}
