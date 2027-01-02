//! `gx-core::control::replace::entry::price`: what a permanent's own text lets its controller pay as it
//! enters, and what hangs on it (`gx_prog::enter::Price`; CR 614.1c, 614.12a, 118.12, 119.4).
//!
//! The price is one part of a cost. What can be taken for it is asked of the cost code
//! (`activate::costs`), and so is the event that pays it; there is no other test here of whether it can be
//! paid. One that can't be paid is not offered (CR 118.3) and counts as declined.
//!
//! A price in life is a question of two answers, its mark holding the amount in its operand; what the player
//! pays for another permanent of the batch is taken off first: two such lands that enter together are asked
//! one after the other. A price in objects is one pick list: fewer picks than it takes pay nothing. A price of
//! any number takes what is picked. Beside another price of the same player that is no choice they are picked
//! one at a time ([`joint`], CR 614.12b), the mark counting those paid in its operand. What pays stands in the mark's place, so that the replacements of a loss of
//! life, a discard or a sacrifice meet it like any other payment.
//!
//! Design: [07-replacement.md](../../../../../../docs/hld/07-replacement.md).

mod joint;

use gx_prog::enter::{Price, price};
use gx_prog::op::ANY_MOST;
use gx_prog::part::{self, from};
use gx_prog::spell::Leg;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use gx_view::derive::{Buffer, ViewId};

use super::super::super::activate::costs;
use super::super::{
    Ctx, Flow, FrameRef, GameStore, Off, StepError, act, choose, load, packed, step_error,
};
use super::{frame_row, pending_mark, put_back, put_back_at, turns};
use crate::act::entering::picks::{self, MAX_PICKS};
use crate::control::activate::SLOT_WORDS;
use crate::replace::{self as repl, Rows, result};

/// The words of a set of slots.
const WORDS: usize = SLOT_WORDS / 2;

/// Asks the price of the mark at `row` of `f` of `seat`, or settles it as declined when it can't be paid or
/// the player is gone (CR 118.3, 800.4a). `None`: the question of a price in life, which can be paid.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat): (usize, Option<u8>),
) -> Result<Option<Flow>, StepError> {
    let p = of(cx, f, row);
    let ok = match seat {
        None => false,
        Some(s) if p.life() != 0 => payable(cx, f, row, s),
        Some(s) => pose(cx, f, (row, s), &p)?,
    };
    if !ok {
        settle(cx, f, row, (seat.unwrap_or(0), None))?;
        return Ok(Some(Flow::Continue));
    }
    Ok((p.life() == 0).then_some(Flow::Continue))
}

/// The price of the permanent the mark at `row` of `f` is for.
fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Price {
    super::copy::entering_entry(cx, f, row).map_or(Price::NONE, |e| e.price)
}

/// Poses the pick list of price `p` to `seat`: whether enough can be taken for it.
fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat): (usize, u8),
    p: &Price,
) -> Result<bool, StepError> {
    let mark = frame_row(cx, f, &Off::at(G::SLOTS), row);
    let (me, paid) = (mark.a, mark.c() as usize);
    let mut open = [0u64; WORDS];
    let all = offered(cx, f, (seat, me), &p.part, &mut open)?;
    let need = usize::from(p.part.n).saturating_sub(paid);
    let spare = joint::spare(cx, f, (row, seat), (p, need), &mut open)?;
    let n = spare.unwrap_or(all);
    if n == 0 || all < need {
        return Ok(false);
    }
    let zones = match p.part.part().from {
        from::HAND => choose::kind::HAND_ZONE,
        from::YARD => choose::kind::GRAVE_ZONE,
        _ => 0,
    };
    let most = match need {
        0 => n,
        _ if spare.is_some() => 1,
        _ => need,
    };
    let spec = choose::Spec {
        kind: choose::kind::OBJECT | zones,
        seat,
        min: if p.must || paid != 0 { most as u8 } else { 0 },
        max: room(cx, f, row, most)?,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    let at = packed::ask(cx, f, &spec)?;
    for (w, word) in open.into_iter().enumerate() {
        for b in (0..64).filter(|b| word >> b & 1 != 0) {
            choose::object::mark(cx, at, (64 * w + b) as u16)?;
        }
    }
    choose::clamp_bounds(cx, at)?;
    Ok(true)
}

/// How many picks a list of up to `most` takes: each is one row more, and a batch holds `MAX_ROWS`.
fn room<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    most: usize,
) -> Result<u8, StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let read = load(cx, f, &mut rows);
    let left = picks::most((cx.env.derive.prog, cx.g.regions().patches), &rows, row);
    cx.env.derive.work.put_repl(rows.into_buf());
    read?;
    Ok(left.min(most.min(usize::from(MAX_PICKS)) as u8))
}

/// Marks in `open` what `seat` may take for part `l` of permanent `me`, and counts it: what the cost code
/// says, less, for a part that moves it, what the batch moves already (CR 614.13a, 614.13b).
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, me): (u8, u32),
    l: &Leg,
    open: &mut [u64; WORDS],
) -> Result<usize, StepError> {
    cx.pull(ViewId::Chars)?;
    let who = (seat, ObjRef::from_u32(me).slot, false, None, None);
    costs::each_unordered(cx, l, who, |s| {
        if let Some(w) = open.get_mut(usize::from(s) / 64) {
            *w |= 1 << (s % 64);
        }
        true
    });
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    // Engine point (CR 614.13a, 614.13b): wrong, what the batch moves already is taken for it too.
    let twice = gx_state::mutant::on("enter-price-takes-what-moves-already");
    // The permanent is on its way out of the hand it may still lie in: it is not shown for itself.
    if let Some(w) = open.get_mut(usize::from(who.1) / 64) {
        *w &= !(1 << (who.1 % 64));
    }
    for i in (0..k).filter(|_| l.part().gives() && !twice) {
        let ev = frame_row(cx, f, &o, i);
        let slot = ObjRef::from_u32(ev.a).slot;
        if ev.event_kind() == Some(K::ZoneMove)
            && let Some(w) = open.get_mut(usize::from(slot) / 64)
        {
            *w &= !(1 << (slot % 64));
        }
    }
    Ok(open.iter().map(|w| w.count_ones() as usize).sum())
}

/// Whether `f` waits for the picks of a price.
pub(super) fn waits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<usize> {
    let (row, link) = pending_mark(cx, f)?;
    (link == crate::chosen::ENTER_PRICE_LINK).then_some(row)
}

/// Settles the price of the mark at `row` of `f` with the picks of the `Choose` frame `pick` above it.
pub(super) fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    pick: Option<FrameRef>,
    f: FrameRef,
    row: usize,
) -> Result<(), StepError> {
    let mut objs = [0u32; MAX_PICKS as usize];
    let n = pick.map_or(0, |p| choose::picked_objs(cx, p, &mut objs));
    let single = pick.is_some_and(|p| choose::most(cx, p) == 1);
    if pick.is_some() {
        cx.pop()?;
    }
    let p = of(cx, f, row);
    let seat = super::mark_seat(cx, f, row).unwrap_or(0);
    let objs = objs.get(..n).unwrap_or(&[]);
    let before = frame_row(cx, f, &Off::at(G::SLOTS), row).c() as usize;
    let paid = n != 0 && before + n >= usize::from(p.part.n);
    if n != 0 && !paid && single {
        return part_paid(cx, f, row, (seat, objs));
    }
    settle(cx, f, row, (seat, paid.then_some(objs)))
}

/// Pays the mark at `row` of `f` in part, with `objs` of `seat`: it stays, and counts them.
fn part_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    (seat, objs): (u8, &[u32]),
) -> Result<(), StepError> {
    let p = of(cx, f, row);
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = load(cx, f, &mut rows).and_then(|(batch, cursor)| {
        let k = rows.n;
        let mark = rows.ev.get_mut(row).ok_or(StepError::BadFrame(f.at))?;
        *mark = mark.with_c(mark.c() + objs.len() as u32);
        let me = mark.a;
        pay(cx, f, &mut rows, (row, batch), (seat, me, objs), &p)?;
        let cursor = turns::moved(f.pc, cursor, (row, k), &rows);
        put_back(cx, f, &rows, (batch, cursor), false)
    });
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// Puts what pays `p` with `objs` of `seat`, for permanent `src`, into the batch before row `row`.
fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
    (row, batch): (usize, u16),
    (seat, src, objs): (u8, u32, &[u32]),
    p: &Price,
) -> Result<(), StepError> {
    let by = costs::event::By {
        seat,
        src,
        cycling: false,
    };
    for &o in objs.iter().rev() {
        let part = (p.part.kind, p.part.n);
        if let Some(ev) = costs::event::paying(cx, part, ObjRef::from_u32(o), by) {
            let ev = Event { batch, ..ev };
            crate::act::entering::insert(rows, row, ev)
                .map_err(|e| step_error(act::ActError::Replace(e), f))?;
        }
    }
    Ok(())
}

/// Whether `seat` can pay what the mark at `row` of `f` asks (CR 119.4, 119.8), after what the batch
/// takes from it already.
pub(super) fn payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    seat: u8,
) -> bool {
    // Engine point (CR 119.4): wrong, it is asked whatever the player's life.
    if gx_state::mutant::on("enter-price-asked-at-any-life") {
        return true;
    }
    let n = frame_row(cx, f, &Off::at(G::SLOTS), row).c();
    let n = n.saturating_add(taken(cx, f, seat));
    super::super::super::pay::can_pay_life(cx, seat, i32::try_from(n).unwrap_or(i32::MAX))
}

/// The life the batch of `f` takes from `seat` already.
fn taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> u32 {
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    let mut n = 0u32;
    // Engine point (CR 119.4): wrong, the life paid for another permanent counts as still there.
    for i in (0..k).filter(|_| !gx_state::mutant::on("enter-price-forgets-the-other")) {
        let ev = frame_row(cx, f, &o, i);
        if ev.event_kind() == Some(K::LoseLife) && ev.seat() == seat {
            n = n.saturating_add(ev.b);
        }
    }
    n
}

/// The most life the chooser of the first waiting mark of `f` can pay as the permanent enters (CR 119.4,
/// 119.8), after what the batch takes from them already; a question offers no number past [`ANY_MOST`].
pub(in crate::control) fn most_life<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    let (row, _) = pending_mark(cx, f)?;
    let seat = super::mark_seat(cx, f, row)?;
    let have = cx.g.regions().seats.get(usize::from(seat))?.life;
    let left = have.saturating_sub_unsigned(taken(cx, f, seat));
    let can = super::super::super::pay::can_pay_life(cx, seat, left);
    let most = left.clamp(0, i32::from(ANY_MOST)) as u8;
    Some(if can { most } else { 0 })
}

/// The mark `link` at `row` of `f` was answered with `n`. When that is the life paid as the permanent enters, its
/// chooser loses it with the batch (CR 119.4, 614.12), and the mark keeps the number (CR 607.2d).
pub(super) fn pay_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link): (usize, u16),
    n: u16,
) -> Result<(), StepError> {
    if link != crate::chosen::CHOSEN_NUMBER_LINK
        || n == 0
        || !super::copy::entering_entry(cx, f, row).is_some_and(|e| e.any_life())
        // Engine point (CR 119.4): wrong, nothing is paid.
        || gx_state::mutant::on("enter-life-not-lost")
    {
        return Ok(());
    }
    let seat = super::mark_seat(cx, f, row).ok_or(StepError::BadFrame(f.at))?;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = load(cx, f, &mut rows).and_then(|(batch, cursor)| {
        let k = rows.n;
        let mark = *rows.rows().get(row).ok_or(StepError::BadFrame(f.at))?;
        let lost = Event::lose_life(batch, seat, u32::from(n), mark.a);
        crate::act::entering::insert(&mut rows, row + 1, lost)
            .map_err(|e| step_error(act::ActError::Replace(e), f))?;
        let cursor = turns::moved(f.pc, cursor, (row + 1, k), &rows);
        put_back(cx, f, &rows, (batch, cursor), false)
    });
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// Settles the mark at `row` of `f`: with `paid`, `seat` pays with those objects, none for a price in life; else
/// what hangs on it happens as if it was declined.
pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    (seat, paid): (u8, Option<&[u32]>),
) -> Result<(), StepError> {
    let p = of(cx, f, row);
    let me = frame_row(cx, f, &Off::at(G::SLOTS), row).a;
    let good = paid.is_some() || p.or_control && controls(cx, (seat, me), &p)?;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = settle_with(cx, f, row, (seat, paid, good), &p, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// Whether `seat` controls a permanent like the card it could show: what a behold could take from the
/// battlefield (CR 701.4a).
fn controls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, me): (u8, u32),
    p: &Price,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let l = Leg {
        kind: part::BEHOLD,
        ..p.part
    };
    let bf = gx_state::zone::battlefield(super::zone_seats(cx));
    let who = (seat, ObjRef::from_u32(me).slot, false, None, None);
    let mut open = [0u64; WORDS];
    costs::each_unordered(cx, &l, who, |s| {
        if let Some(w) = open.get_mut(usize::from(s) / 64) {
            *w |= 1 << (s % 64);
        }
        true
    });
    let has = |i: usize| open.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0);
    let mut slots = cx.g.regions().slots.iter().enumerate();
    let one = slots.any(|(i, s)| s.zone == bf && has(i));
    // Engine point (CR 614.1c): wrong, only a card shown counts.
    Ok(one && !gx_state::mutant::on("enter-price-control-does-not-count"))
}

fn settle_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    (seat, paid, good): (u8, Option<&[u32]>, bool),
    p: &Price,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let (batch, cursor) = load(cx, f, rows)?;
    let k = rows.n;
    let e = |e| step_error(act::ActError::Replace(e), f);
    let mark = *rows.rows().get(row).ok_or(StepError::BadFrame(f.at))?;
    if p.earns() {
        let each = if p.then == price::EACH {
            paid.map_or(0, <[u32]>::len) as u32
        } else {
            u32::from(good)
        };
        // Engine point (CR 614.1c): wrong, one that was declined earns too.
        let each = if gx_state::mutant::on("enter-price-earns-unpaid") {
            each.max(1)
        } else {
            each
        };
        picks::set_counters(rows, (row, mark.a), each * u32::from(p.n));
    }
    // While the own effects of the batch wait for the order the answered mark stays, so that phase 1
    // does not ask again; `chosen::settled` takes it out (CR 614.5).
    if rows.result & result::OWN_DEFERRED != 0 {
        let done = mark.with_b(u32::from(mark.b as u16) | u32::from(!good) << 16);
        crate::act::entering::insert(rows, row + 1, done).map_err(e)?;
    }
    rows.remove(row);
    // Engine point: wrong, nothing is paid (CR 119.4, 118.12).
    let paid = paid.filter(|_| !gx_state::mutant::on("enter-price-not-lost"));
    if let Some(objs) = paid {
        if p.life() != 0 {
            let lost = Event::lose_life(batch, seat, mark.c(), mark.a);
            crate::act::entering::insert(rows, row, lost).map_err(e)?;
        }
        pay(cx, f, rows, (row, batch), (seat, mark.a, objs), p)?;
    }
    // Engine point: wrong, it enters untapped though nothing was paid (CR 614.1c).
    let gone = if !good && !gx_state::mutant::on("enter-price-declined-untapped") {
        unpaid(cx, rows, (row, mark.a), p.then).map_err(e)?
    } else {
        None
    };
    if let Some(at) = gone {
        let (step, cursor) = turns::unmade(f.pc, cursor, at);
        return put_back_at(cx, f, rows, (step, batch, cursor), false);
    }
    let cursor = turns::moved(f.pc, cursor, (row, k), rows);
    put_back(cx, f, rows, (batch, cursor), false)
}

/// The move before row `row` that puts `me` onto the battlefield, for nothing paid: tapped, or to its owner's
/// graveyard instead, where a token is not made at all (CR 614.1a, 614.1d, 111.1): then the row that is gone.
fn unpaid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut Rows<'_>,
    (row, me): (usize, u32),
    then: u8,
) -> Result<Option<usize>, repl::ReplError> {
    use gx_prog::repl::routine;
    let slot = ObjRef::from_u32(me).slot;
    let moves =
        |r: &Event| r.event_kind() == Some(K::ZoneMove) && ObjRef::from_u32(r.a).slot == slot;
    let Some(at) = (0..row)
        .rev()
        .find(|&i| rows.rows().get(i).is_some_and(moves))
    else {
        return Ok(None);
    };
    let n = rows.n;
    match then {
        price::TAPPED => {
            if let Some(mv) = rows.ev.get_mut(at) {
                *mv = crate::act::entering::own::entered_tapped(mv);
            }
        }
        price::BURIED => {
            let to = u16::from(crate::exec::zone_code::GRAVEYARD);
            let id = u16::from(routine::REDIRECT) << 12 | to;
            repl::rewrite(cx.g, &cx.d.view(), rows, at, id)?;
        }
        _ => {}
    }
    Ok((rows.n < n).then_some(at))
}
