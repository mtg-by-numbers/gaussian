//! `gx-core::control::replace::entry::copy`: the "may enter as a copy" choice of an entry-stage
//! frame: its options, the answer none, and the restage once answered (docs/hld/07-replacement.md,
//! "Entering as a copy"; CR 614.1c, 707.2).

use gx_state::event::emit::RECORD_WORDS;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer as _;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, act, step_error};
use super::{frame_row, mark_seat, packed, pending_mark, rebuilt_ahead};
use crate::act::entering::copying::{Chain, enters_as};
use crate::replace::Rows;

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

/// Runs `each` on the slot of every permanent the pending copy choice at `row` of `f` offers
/// `seat`, in battlefield order, until it answers false; returns how many it saw (`None`: the
/// entering face or its view is gone). They are the permanents on the battlefield now that pass
/// the face's filter as `chars` reads them (CR 707.2); the choice does not target.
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
        m.event_kind() == Some(gx_state::event::EventKind::ZoneMove)
            && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    })?;
    let (card, face) = crate::act::entering::chapter::move_face(cx.g, prog, &mv)?;
    // An ask that follows an answer is the copied card's ability (CR 707.5, 614.12).
    let mut entry = prog.entry(card, face);
    let chain = answers(cx, f, row, &entry);
    if let Some(v) = chain.last() {
        entry = crate::act::entering::copying::copied_entry(prog, v);
    }
    let (c, _) = entry.copies()?;
    cx.pull(gx_view::derive::ViewId::Chars).ok()?;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = gx_state::zone::battlefield(r.n);
    let fcx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::EMPTY
    };
    let mut n = 0;
    for &h in gx_state::zone::segment(r.order, r.zones, r.index, bf) {
        let h = usize::from(h);
        let Some(s) = r.slots.get(h) else {
            continue;
        };
        let Some(e) = gx_view::chars::get(&v, h) else {
            continue;
        };
        if s.status & gx_state::zone::status::PHASED_OUT != 0 {
            continue;
        }
        let obj = gx_state::store::ObjRef {
            slot: h as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let mut cand = gx_view::chars::candidate(prog, &e, obj, &c.filter, Some(s));
        crate::facts::fill_turn_history(&mut cand, &c.filter, &r, h);
        if gx_prog::filter::test(&c.filter, &cand, &fcx) && !chain.had(prog, e.copy) {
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
        m.event_kind() == Some(gx_state::event::EventKind::ZoneMove)
            && gx_state::store::ObjRef::from_u32(m.a).slot == slot
    })?;
    crate::act::entering::chapter::move_face(cx.g, prog, &mv)
}

/// The characteristics of the object of the staged row `row` of `f` as it enters (CR 614.12): those of
/// what it copies, those of a created token's face, else its own.
pub(super) fn entering_chars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat): (usize, u8),
) -> Option<gx_state::store::d06_layers::ChEntry> {
    if let Some(v) = enters_as(copied_value(cx, f, row)) {
        let prog = cx.env.derive.prog;
        return Some(crate::act::entering::aura::copy_entry(prog, v, seat));
    }
    let o = Off::at(G::SLOTS);
    let me = frame_row(cx, f, &o, row).a;
    let si = usize::from(gx_state::store::ObjRef::from_u32(me).slot);
    if let Some(e) = created_entry(cx, f, row, si) {
        return Some(e);
    }
    cx.pull(gx_view::derive::ViewId::Chars).ok()?;
    gx_view::chars::get(&cx.d.view(), si)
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
        if ev.event_kind() != Some(gx_state::event::EventKind::CeAdd) {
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
    batch: u16,
) -> Result<act::Acted, StepError> {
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
    rebuilt_ahead(cx, f, rows, (batch, Ok(0)))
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
            m.event_kind() == Some(gx_state::event::EventKind::ZoneMove)
                && gx_state::store::ObjRef::from_u32(m.a).slot as usize == si
        })
        .filter(|m| m.cause == gx_state::zone::Cause::Create as u8)
        .map(|m| gx_view::chars::face_entry(prog, m.b as u16, (m.b >> 16) as u8))
}
