//! `gx-core::control::replace::entry::copy`: the "may enter as a copy" choice of an entry-stage
//! frame: its options, the answer none, and the restage once answered (docs/hld/07-replacement.md,
//! "Entering as a copy"; CR 614.1c, 707.2).

use gx_prog::static_cond::zone_bit;
use gx_state::event::emit::RECORD_WORDS;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer as _;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, act, step_error};
use super::{frame_row, mark_seat, packed, pending_mark, rebuilt_ahead, turns};
use crate::act::entering::copying::{Chain, enters_as};
use crate::act::entering::late::is_create;
use crate::replace::{Rows, creation};

/// The row and seat of the "may enter as a copy" choice the entry-stage frame `f` asks now
/// (CR 614.1c, 707.2); `None` for any other mark.
pub(in crate::control) fn copy_choice<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(usize, u8)> {
    let (row, link) = pending_mark(cx, f)?;
    if link != crate::chosen::ENTRY_COPY_LINK {
        return None;
    }
    Some((row, mark_seat(cx, f, row)?))
}

/// What the filter `f` of the copy choice of `seat` reads that is no candidate's, for the object that enters by the row
/// `mv`. A number is read as the choice is made, of the spell that is about to enter (CR 601.2h, 614.12a); for a token
/// none was cast.
fn copy_cx<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &gx_prog::filter::Filter,
    seat: u8,
    mv: &Event,
) -> Option<gx_prog::filter::FilterCx> {
    let mut fcx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::EMPTY
    };
    if f.ops_n != 0 {
        fcx.source = if is_create(mv) { 0 } else { mv.a };
        crate::filter_cx::read::fill(cx, f, &mut fcx, mv.a).ok()?;
    }
    Some(fcx)
}

/// Runs `each` on the slot of everything the pending copy choice at `row` of `f` offers
/// `seat`, in zone order, until it answers false; returns how many it saw (`None`: the
/// entering face or its view is gone). They are the permanents on the battlefield now, or the cards in the
/// graveyards for a filter that asks for those, that pass the face's filter as `chars` reads them
/// (CR 707.2); the choice does not target. It is made before anything enters (CR 614.12a), so a card that
/// is about to leave a graveyard is still there, the one that enters among them.
pub(in crate::control) fn copy_options<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat): (usize, u8),
    mut each: impl FnMut(usize) -> bool,
) -> Option<usize> {
    let o = Off::at(G::SLOTS);
    let slot = gx_state::store::ObjRef::from_u32(frame_row(cx, f, &o, row).a).slot;
    let prog = cx.env.derive.prog;
    let mv = (0..row).rev().map(|i| frame_row(cx, f, &o, i)).find(|m| {
        m.event_kind() == Some(EventKind::ZoneMove)
            && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    })?;
    let (card, face) = crate::act::entering::chapter::move_face(cx.g, prog, &mv)?;
    // An ask that follows an answer is the copied card's ability (CR 707.5, 614.12).
    let mut entry = prog.entry(card, face);
    let chain = answers(cx, f, row, &entry);
    if let Some(v) = chain.last() {
        entry = crate::act::entering::copying::copied_entry((prog, cx.g.regions().patches), v);
    }
    let (c, _) = entry.copies()?;
    let fcx = copy_cx(cx, &c.filter, seat, &mv)?;
    cx.pull(gx_view::derive::ViewId::Chars).ok()?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let yards = c.filter.only_zone(zone_bit::GRAVEYARD);
    // Engine point (CR 404.1, wrong): only the chooser's own graveyard is looked at.
    let own = gx_state::mutant::on("entry-copy-own-graveyard-only");
    let zones =
        (0..if yards { r.n } else { 1 }).filter(|&p| !yards || !own || p == usize::from(seat));
    let zone = |p| {
        if yards {
            gx_state::zone::graveyard(p)
        } else {
            gx_state::zone::battlefield(r.n)
        }
    };
    let mut n = 0;
    let held = zones.flat_map(|p| gx_state::zone::segment(r.order, r.zones, r.index, zone(p)));
    for &h in held {
        let h = usize::from(h);
        let Some(s) = r.slots.get(h) else {
            continue;
        };
        let Some(e) = gx_view::chars::get(&v, h) else {
            continue;
        };
        // A token in a graveyard is no card (CR 111.6, 111.7).
        let token = yards && s.status & gx_state::zone::status::TOKEN != 0;
        if token || s.status & gx_state::zone::status::PHASED_OUT != 0 {
            continue;
        }
        let obj = gx_state::store::ObjRef {
            slot: h as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let mut cand = gx_view::chars::candidate(prog, &e, obj, &c.filter, Some(s));
        crate::facts::fill_turn_history(&mut cand, &c.filter, &r, h);
        // Engine point (CR 700.4, wrong): any card counts as one put there from the battlefield this turn.
        if yards && gx_state::mutant::on("entry-copy-ignores-arrival") {
            let at = gx_prog::filter::blocked_by::ARRIVED_SHIFT;
            cand.blocked_by &= (1 << at) - 1;
            cand.blocked_by |= gx_state::facts::arrived::BATTLEFIELD << at;
        }
        if gx_prog::filter::test(&c.filter, &cand, &fcx) && !chain.had((prog, r.patches), e.copy) {
            n += 1;
            if !each(h) {
                break;
            }
        }
    }
    Some(n)
}

/// The copiable value the object of the staged row `row` of `f` enters with, when an answer to
/// its "enter as a copy" mark is staged before the row (CR 707.5, 303.4f): the value an Aura's
/// host choice reads the enchant restriction from.
pub(super) fn copied_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Option<u32> {
    answers(cx, f, row, &gx_prog::enter::Entry::NONE).last()
}

/// The card and face whose text applies as the object of the staged row `row` of `f` enters: the copied
/// one's for an object that enters as a copy, else that of the move that makes it (CR 707.2, 614.12).
pub(super) fn entering_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Option<(u16, u8)> {
    use gx_view::ce::part::copy_val;
    let prog = cx.env.derive.prog;
    if let Some(v) = enters_as(copied_value(cx, f, row)) {
        let (card, face) = (copy_val::card(v), copy_val::face(v));
        return (face & copy_val::PROFILE == 0)
            .then(|| (card, gx_view::chars::printed_face(prog, card, face)));
    }
    let o = Off::at(G::SLOTS);
    let slot = gx_state::store::ObjRef::from_u32(frame_row(cx, f, &o, row).a).slot;
    let mv = (0..row).rev().map(|i| frame_row(cx, f, &o, i)).find(|m| {
        m.event_kind() == Some(EventKind::ZoneMove)
            && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    })?;
    crate::act::entering::chapter::move_face(cx.g, prog, &mv)
}

/// What the text of the object of the staged row `row` of `f` says of how it enters: that of [`entering_face`], and of
/// a copy of a merged permanent that of each of its cards (CR 702.140e, 707.2, 614.12).
pub(super) fn entering_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Option<gx_prog::enter::Entry> {
    use crate::act::entering::{chapter, copying, own};
    let prog = cx.env.derive.prog;
    if let Some(v) = enters_as(copied_value(cx, f, row)) {
        let o = Off::at(G::SLOTS);
        let made = |id| {
            (0..row)
                .map(|i| frame_row(cx, f, &o, i))
                .find(|r| r.event_kind() == Some(EventKind::PatchAdd) && r.c() == id)
        };
        let v = copying::on_store(v, made);
        return Some(copying::copied_entry((prog, cx.g.regions().patches), v));
    }
    let o = Off::at(G::SLOTS);
    let slot = gx_state::store::ObjRef::from_u32(frame_row(cx, f, &o, row).a).slot;
    let is = |r: &Event, k: EventKind| r.event_kind() == Some(k);
    let Some(mv) = (0..row).rev().map(|i| frame_row(cx, f, &o, i)).find(|m| {
        is(m, EventKind::ZoneMove) && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    }) else {
        // CR 708.11: "as this is turned face up".
        let up_ev = (0..row).rev().map(|i| frame_row(cx, f, &o, i)).find(|m| {
            is(m, EventKind::TurnFaceUp) && gx_state::store::ObjRef::from_u32(m.a).slot == slot
        })?;
        let si = usize::from(gx_state::store::ObjRef::from_u32(up_ev.a).slot);
        let env = &mut *cx.env;
        let up = gx_view::chars::face_up(
            &*cx.g,
            &mut *cx.d,
            &env.derive.prog,
            &mut env.derive.work,
            si,
        )
        .ok()??;
        let face = gx_view::ce::part::copy_val::face(up.copy);
        return (face & gx_view::ce::part::copy_val::PROFILE == 0).then(|| {
            env.derive
                .prog
                .turn_entry(gx_view::ce::part::copy_val::card(up.copy), face)
        });
    };
    if mv.cause != gx_state::zone::Cause::Create as u8 {
        let (card, face) = chapter::move_face(cx.g, prog, &mv)?;
        return Some(prog.entry(card, face));
    }
    // The exceptions made with the token, the last and what that is made on: `Exceptions` reads no other.
    let id = own::create_patch(&mv);
    let mut made = [mv; 2];
    let mut want = u32::from(id);
    for to in &mut made {
        let rows = (0..row).map(|i| frame_row(cx, f, &o, i));
        let Some(r) = rows
            .filter(|r| is(r, EventKind::PatchAdd))
            .find(|r| r.c() == want)
        else {
            break;
        };
        want = gx_state::event::emit::patch::patch_from_row(&r).map_or(0, |p| u32::from(p.parent));
        *to = r;
    }
    own::create_entry((prog, cx.g.regions().patches), &made, &mv)
}

/// The answers the object of mark `row` of `f` was already given, read from the records staged
/// before the mark; `printed` is the entry of the card that enters.
fn answers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    printed: &gx_prog::enter::Entry,
) -> Chain {
    let o = Off::at(G::SLOTS);
    let at = f.at as usize;
    let me = frame_row(cx, f, &o, row).a;
    let (k, m) = (cx.read(at + o.count(), 2), cx.read(at + o.runs(), 1));
    let pay = if packed::is(f) {
        packed::pay_at(cx.g, f, &o).map_or(usize::MAX / 2, |pay| at + pay)
    } else {
        at + o.run(k as usize, m as usize)
    };
    let mut chain = Chain::new(printed);
    for i in 0..row {
        let ev = frame_row(cx, f, &o, i);
        if ev.event_kind() != Some(EventKind::CeAdd) {
            continue;
        }
        let mut words = [0u16; RECORD_WORDS];
        for (j, w) in words.iter_mut().enumerate() {
            *w = cx.read(pay + 2 * (ev.a as usize + j), 2) as u16;
        }
        chain.take(me, &words);
    }
    chain
}

/// Stages the entries of the moves whose "enter as a copy" mark is answered
/// ([`crate::act::entering::copying::restage`]) and goes on as a departure rebuild does: asks the
/// read-ahead marks they staged, else runs phase 1.
#[cold]
#[inline(never)]
pub(super) fn copy_staged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
    (batch, cursor): (u16, usize),
) -> Result<act::Acted, StepError> {
    // The slot of the token the question is about: it goes on behind it, also when the answer put a row before it.
    let token = if turns::is_turn(cursor) {
        None
    } else {
        let row = super::super::decode::asked_row(f, rows, cursor)?;
        rows.rows().get(row).map(creation::slot)
    };
    let used = super::super::stage::payload_need(&mut *cx.g, rows, cx.env.staging)?;
    let env = &mut *cx.env;
    crate::act::entering::copying::restage(
        &mut *cx.g,
        &mut *cx.d,
        &mut env.derive,
        rows,
        (&mut *env.staging, used),
    )
    .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    // A token that would be a copy of an Aura with nothing to enchant is not created (CR 303.4g).
    let there = |t| (rows.rows().iter()).any(|r| is_create(r) && creation::slot(r) == t);
    let gone = token.is_some_and(|t| !there(t));
    let place = if gone { Err(cursor - 1) } else { Ok(cursor) };
    rebuilt_ahead(cx, f, rows, (batch, place))
}

/// Writes "copies nothing" (answer 0) into the pending copy mark `row` of `f`: no permanent to
/// copy, or no chooser left (CR 800.4a), so the permanent enters as printed.
#[cold]
#[inline(never)]
pub(super) fn copy_none<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let at = packed::spot(cx.g, f, &o, row)? + 8;
    cx.set(at, 4, u64::from(crate::chosen::ENTRY_COPY_LINK))
}

/// The entry of the token the move before mark `row` of `f` creates in slot `si`: a created
/// token (a copy of an Aura token) is not in its slot yet (CR 707.2, 303.4f).
pub(super) fn created_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    si: usize,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    let o = Off::at(G::SLOTS);
    let prog = cx.env.derive.prog;
    (0..row)
        .rev()
        .map(|i| frame_row(cx, f, &o, i))
        .find(|m| {
            m.event_kind() == Some(EventKind::ZoneMove)
                && gx_state::store::ObjRef::from_u32(m.a).slot as usize == si
        })
        .filter(|m| m.cause == gx_state::zone::Cause::Create as u8)
        .map(|m| gx_view::chars::face_entry(prog, m.b as u16, (m.b >> 16) as u8))
}
