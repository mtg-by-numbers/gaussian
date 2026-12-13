//! `gx-core::control::replace::entry::copy`: the "may enter as a copy" choice of an entry-stage
//! frame: its options, the answer none, and the restage once answered (docs/hld/07-replacement.md,
//! "Entering as a copy"; CR 614.1c, 707.2).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer as _;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, act, step_error};
use super::{frame_row, mark_seat, pending_mark, rebuilt_ahead};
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
    let (mut card, mut face) = crate::act::entering::chapter::move_face(cx.g, prog, &mv)?;
    // An ask that follows an answer holds the copied value the entry has so far: the ability asking
    // is that card's (CR 707.5, 614.12).
    let held = frame_row(cx, f, &o, row).c();
    if held != 0 {
        let v = held.wrapping_sub(1);
        let cv = gx_view::ce::part::copy_val::face;
        (card, face) = (
            gx_view::ce::part::copy_val::card(v),
            gx_view::chars::printed_face(prog, gx_view::ce::part::copy_val::card(v), cv(v)),
        );
    }
    let entry = prog.entry(card, face);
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
        if gx_prog::filter::test(&c.filter, &cand, &fcx) {
            n += 1;
            if !each(h) {
                break;
            }
        }
    }
    Some(n)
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
    rebuilt_ahead(cx, f, rows, batch)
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
    let at = f.at as usize + o.rows() + 16 * row + 8;
    cx.set(at, 4, u64::from(crate::chosen::ENTRY_COPY_LINK))
}
