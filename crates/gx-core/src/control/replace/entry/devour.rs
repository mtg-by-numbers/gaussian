//! `gx-core::control::replace::entry::devour`: the pick-list entry choices of an
//! entry-stage frame: devour's creatures to sacrifice (CR 702.82a) and
//! amplify's cards to reveal (CR 702.38a), asked before phase 1 runs (CR 614.12a)
//! as one `Choose` frame of the object kind with a minimum of none and a `DONE`.
//! [`picked`] writes the picks into the held batch: a sacrifice (or a reveal)
//! row before the entering move, the entering permanent's +1/+1 counter row set
//! to the amount the picks earn, and the devoured number on its mark (CR 702.82b).
//! A list with no candidate, or a chooser who left, settles with no picks.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer as _, ViewId};

use super::super::{
    AHEAD, Ctx, Flow, FrameRef, GameStore, Off, StepError, act, choose, load, step_error,
    suspend_ahead, suspend_entry, under_mark,
};
use super::pending_mark;
use crate::act::entering::copying;
use crate::act::entering::picks::{self, MAX_PICKS, Offer, plus_row};
use crate::chosen::{AMPLIFY_LINK, DEVOUR_LINK};
use crate::replace::{self as repl, Rows};

/// Asks the pick list of mark `link` at row `row` of `f` of `seat`, or settles it
/// with no picks when `seat` is gone (CR 800.4a).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link, seat): (usize, u16, Option<u8>),
) -> Result<Flow, StepError> {
    match seat {
        Some(s) => pose(cx, f, (row, link, s)),
        None => picked(cx, None, f).map(|()| Flow::Continue),
    }
}

/// Poses the pick list of mark `link` at row `row` of `f` to `seat` (CR 614.12a):
/// the candidates are marked once, as it is posed, and leave out what the batch moves already.
fn pose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link, seat): (usize, u16, u8),
) -> Result<Flow, StepError> {
    let hand = link == AMPLIFY_LINK;
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let entry = super::copy::entering_entry(cx, f, row);
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let read = load(cx, f, &mut rows);
    // Read before the list opens (CR 614.12, 702.38a).
    let mine = if hand && read.is_ok() {
        picks::entering(cx.g, (prog, &cx.d.view()), rows.rows(), row)
    } else {
        None
    };
    let mut offer = Offer::new(link, seat, mine, entry.as_ref());
    rows.rows().iter().for_each(|ev| offer.staged(ev));
    let max = picks::most((prog, cx.g.regions().patches), &rows, row);
    cx.env.derive.work.put_repl(rows.into_buf());
    read?;
    let spec = choose::Spec {
        kind: choose::kind::OBJECT | if hand { choose::kind::HAND_ZONE } else { 0 },
        seat,
        min: 0,
        max,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    let at = super::packed::ask(cx, f, &spec)?;
    cx.pull(ViewId::Chars)?;
    for i in 0..cx.g.regions().slots.len() {
        if offer.takes(cx.g, (prog, &cx.d.view()), i) {
            choose::object::mark(cx, at, i as u16)?;
        }
    }
    // CR 608.2d, 614.17b: what can't be sacrificed can't be devoured. Engine point: wrong, it is offered and counts.
    if !hand && !gx_state::mutant::on("devour-offers-a-barred-sacrifice") {
        choose::object::leave_out_forbidden(cx, at, Cause::Sacrifice)?;
    }
    choose::clamp_bounds(cx, at)?;
    Ok(Flow::Continue)
}

/// Settles the pick-list mark pending in `Replace` frame `g` with the picks of
/// the `Choose` frame `pick` above it (none: no list was posed): pops them and
/// puts the batch back where it was (CR 614.12a, 702.82a, 702.38a).
pub(in crate::control) fn picked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    pick: Option<FrameRef>,
    g: FrameRef,
) -> Result<(), StepError> {
    if let Some(row) = super::price::waits(cx, g) {
        return super::price::picked(cx, pick, g, row);
    }
    let mut objs = [0u32; MAX_PICKS as usize];
    let n = pick.map_or(0, |p| choose::picked_objs(cx, p, &mut objs));
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), g))?;
    let out = settle(cx, pick, g, objs.get(..n).unwrap_or(&[]), &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    pick: Option<FrameRef>,
    g: FrameRef,
    objs: &[u32],
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let (batch, cursor) = load(cx, g, rows)?;
    let Some((row, link)) = pending_mark(cx, g) else {
        return Ok(());
    };
    let e = |e| step_error(act::ActError::Replace(e), g);
    let mark = rows
        .rows()
        .get(row)
        .copied()
        .ok_or(StepError::BadFrame(g.at))?;
    let me = mark.a;
    let mv = (0..row)
        .rev()
        .find(|&i| {
            rows.rows().get(i).is_some_and(|m| {
                m.event_kind() == Some(K::ZoneMove)
                    && ObjRef::from_u32(m.a).slot == ObjRef::from_u32(me).slot
            })
        })
        .unwrap_or(row);
    let amplify = link == AMPLIFY_LINK;
    // The counters each pick earns: the devour or amplify of the face it enters with.
    let per = super::copy::entering_entry(cx, g, row).map_or(0, |en| {
        u32::from(if amplify { en.amplify } else { en.devour })
    });
    let all = (1u32 << cx.g.regions().n) - 1;
    // CR 707.2, 702.82a: every entering copy keeps its patch when a devoured creature leaves.
    let mut ins = match amplify || objs.is_empty() {
        true => 0,
        false => copying::keep_patch(&mut *cx.g, rows, cx.env.staging).map_err(e)?,
    };
    let mv = mv + ins;
    for &o in objs {
        if !amplify && gx_state::mutant::on("devour-sacrifice-skipped") {
            continue;
        }
        let ev = if amplify {
            // CR 702.38a: each card revealed is shown to every player.
            Event::new(K::Reveal, batch).with_a(o).with_b(all)
        } else {
            let owner =
                cx.g.regions()
                    .slots
                    .get(usize::from(ObjRef::from_u32(o).slot))
                    .map_or(0, |s| s.owner());
            let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
            Event::zone_move(batch, o, to, Cause::Sacrifice)
        };
        crate::act::entering::insert(rows, mv, ev).map_err(e)?;
        ins += 1;
    }
    // CR 702.82a, 702.38a: N counters for each pick, in place of the one the
    // staging held.
    let k = objs.len() as u32;
    let earned = if gx_state::mutant::on("devour-counters-flat") {
        u32::from(k != 0) * per
    } else {
        k.saturating_mul(per)
    };
    picks::settle(rows, row + ins, (k, earned));
    let o = Off::at(G::SLOTS);
    let ahead = cx.read(g.at as usize + o.step(), 1) as u16 == AHEAD;
    under_mark(cx, |cx| {
        if pick.is_some() {
            cx.pop().map_err(act::ActError::Frame)?;
        }
        cx.pop().map_err(act::ActError::Frame)?;
        if ahead {
            suspend_ahead::<J, L, G>(cx.g, cx.d, cx.log, rows, (batch, cursor), cx.env.staging)
        } else {
            suspend_entry::<J, L, G>(cx.g, cx.d, cx.log, rows, batch, cx.env.staging)
        }
        .map_err(act::ActError::Frame)?;
        Ok(())
    })
    .map_err(|e| step_error(e, g))
}

/// Takes one sacrifice off the permanent that the move at row `mv` of `rows` makes: a creature that left
/// with its owner is not devoured (CR 702.82a, 800.4a), so its mark counts one less and it gets `per`
/// counters less. The counter row may be left with none ([`drop_empty`]).
pub(in crate::control::replace) fn uncount(rows: &mut Rows<'_>, mv: usize, per: u32) {
    // Engine point (CR 702.82a, 800.4a): wrong, a creature that left with its owner still counts.
    if gx_state::mutant::on("devour-counts-a-creature-that-left") {
        return;
    }
    let Some(slot) = rows.rows().get(mv).map(|m| ObjRef::from_u32(m.a).slot) else {
        return;
    };
    let Some(at) = (mv + 1..rows.n).find(|&i| {
        rows.rows().get(i).is_some_and(|r| {
            crate::act::entering::chosen::link_of(r) == Some(DEVOUR_LINK)
                && ObjRef::from_u32(r.a).slot == slot
        })
    }) else {
        return;
    };
    let Some(mark) = rows.ev.get_mut(at) else {
        return;
    };
    let me = mark.a;
    let n = (mark.b >> 16).saturating_sub(1);
    *mark = mark.with_b(u32::from(DEVOUR_LINK) | n << 16);
    if let Some(r) = plus_row(rows, (at, me)).and_then(|i| rows.ev.get_mut(i)) {
        let left = (r.c() >> 8).saturating_sub(per);
        *r = r.with_c(r.c() & 0xff | left << 8);
    }
}

/// Drops the counter rows [`uncount`] left with no counter; `cursor` is phase 1's.
pub(in crate::control::replace) fn drop_empty(rows: &mut Rows<'_>, cursor: &mut usize) {
    let mut i = 0;
    while i < rows.n {
        let empty = |r: &Event| r.event_kind() == Some(K::AddCounters) && r.c() >> 8 == 0;
        if !rows.rows().get(i).is_some_and(empty) {
            i += 1;
            continue;
        }
        if i == *cursor {
            rows.result &= !crate::replace::result::OWN_APPLIED;
        }
        rows.remove(i);
        *cursor -= usize::from(i < *cursor);
    }
}
