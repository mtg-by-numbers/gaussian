//! `gx-core::control::replace::entry`: the `Replace` frame's entry stage
//! (CR 614.1c, 614.12, 607.2, 607.2f, 205.3m, 105.1, 800.4a): the "as this
//! enters, choose a creature type, a colour or a word" questions of a batch.
//!
//! The frame holds the batch after phase 1 has finished, one staged mark row
//! per surviving entry choice (`act::entering::chosen`). [`entry_run`] asks
//! each mark in turn — a `Choose` frame above the `Replace` frame, of kind
//! `TYPE`, `COLOUR` or `WORD`, whose answer [`answer`] writes into the row — and,
//! with no mark left, commits phases 2 to 4 on the batch it held: the answer
//! and the move are one batch, so whatever watches the entry already finds
//! the choice (CR 614.12). A chooser who left the game (CR 800.4a), or a
//! program with no creature type to offer, drops the row instead and the
//! permanent enters with no choice. Run only for a batch with a surviving mark.

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Ctx, Flow, FrameRef, GameStore, Off, StepError, act, choose, load, step_error, suspend_entry,
    under_mark,
};
use crate::replace::{self as repl, Rows};

/// Reads staged event row `i` from `Replace` frame `f`.
fn frame_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: &Off,
    i: usize,
) -> Event {
    let at = f.at as usize + o.rows() + 16 * i;
    let (lo, hi) = (cx.read(at, 8), cx.read(at + 8, 8));
    let row = (u128::from(hi) << 64 | u128::from(lo)).to_le_bytes();
    Event::from_bytes(&row)
}

/// The staged mark row of `f` still waiting for its controller's answer: its
/// row index and the link it names (CR 614.1c, 614.12).
pub(super) fn pending_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(usize, u16)> {
    let o = Off::at(cx.g.regions().slots.len());
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    for i in 0..k {
        let ev = frame_row(cx, f, &o, i);
        if let Some(link) = crate::act::entering::chosen::link_of(&ev)
            && crate::act::entering::chosen::pending(&ev)
        {
            return Some((i, link));
        }
    }
    None
}

/// The seat that chooses for staged mark `row` of `f`: the entering
/// permanent's controller-to-be (CR 614.1c, 614.12, 110.2a, 707.2).
fn mark_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Option<u8> {
    let o = Off::at(cx.g.regions().slots.len());
    let me = frame_row(cx, f, &o, row).a;
    let slot = gx_state::store::ObjRef::from_u32(me).slot;
    for i in (0..row).rev() {
        let m = frame_row(cx, f, &o, i);
        if m.event_kind() == Some(gx_state::event::EventKind::ZoneMove)
            && gx_state::store::ObjRef::from_u32(m.a).slot == slot
        {
            return crate::act::entering::chosen::chooser_in(cx.g, &[m], 1, me);
        }
    }
    crate::act::entering::chosen::chooser_in(cx.g, &[], 0, me)
}

/// The `Choose` kind a mark link asks for.
const fn mark_kind(link: u16) -> u8 {
    if link == crate::chosen::CHOSEN_TYPE_LINK {
        choose::kind::TYPE
    } else if link == crate::chosen::CHOSEN_WORD_LINK || link == crate::chosen::CHOSEN_SIZE_LINK {
        // CR 208.2b, 614.12a: a size choice is one of two listed sizes, the
        // same shape as a word choice, `CHOOSE | 0..1`.
        choose::kind::WORD
    } else {
        choose::kind::COLOUR
    }
}

/// The `Replace` frame's entry stage (CR 614.1c, 614.12, 607.2): asks the
/// controller-to-be of the first staged move whose entry chooses a creature
/// type, a colour or a word; a chooser who left the game (CR 800.4a), or a
/// program with nothing to offer, drops that mark row and the permanent enters
/// with no choice; with no mark left, phases 2 to 4 commit the batch.
pub(super) fn entry_run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let Some((row, link)) = pending_mark(cx, f) else {
        return entry_commit(cx, f);
    };
    let seats = cx.seats();
    let live = cx.live_mask();
    let seat = mark_seat(cx, f, row).filter(|&s| choose::has(live, s) && usize::from(s) < seats);
    let askable = seat.is_some() && choose::any_candidate(cx.env.derive.prog, link);
    let Some(seat) = seat.filter(|_| askable) else {
        return entry_drop(cx, f, row);
    };
    let spec = choose::Spec {
        kind: mark_kind(link),
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    choose::push(cx, &spec)?;
    Ok(Flow::Continue)
}

/// Commits phases 2 to 4 on an entry-stage frame whose marks are all answered
/// (phase 1 already finished before `ENTRY` was entered; 07 "Flow").
fn entry_commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let buried = super::buried::before(cx, f)?;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = entry_finish(cx, f, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    match out {
        Ok(acted) => {
            crate::control::sba::resumed(cx, acted)?;
            if let (act::Acted::Done { .. }, Some(b)) = (acted, buried) {
                super::buried::after(cx, b)?;
            }
            Ok(Flow::Continue)
        }
        Err(e) => Err(e),
    }
}

/// Pops the entry-stage frame and commits its final batch directly (phases 2 to 4).
fn entry_finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<act::Acted, StepError> {
    let (batch, _cursor) = load(cx, f, rows)?;
    under_mark(cx, |cx| {
        cx.pop().map_err(act::ActError::Frame)?;
        let env = &mut *cx.env;
        act::commit_done::<J, L, G>(
            cx.g,
            cx.d,
            cx.log,
            &mut env.derive,
            rows,
            batch,
            env.staging,
        )
    })
    .map_err(|e| step_error(e, f))
}

/// Drops staged mark `row` of the entry-stage frame `f` and puts the batch
/// back in its entry stage (CR 800.4a: no choice is made, and the permanent
/// still enters). The frame is popped and pushed again, since a row cannot
/// be removed from a frame in place.
#[cold]
#[inline(never)]
fn entry_drop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<Flow, StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = entry_drop_with(cx, f, row, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out.map(|()| Flow::Continue)
}

fn entry_drop_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let (batch, _cursor) = load(cx, f, rows)?;
    rows.remove(row);
    under_mark(cx, |cx| {
        cx.pop().map_err(act::ActError::Frame)?;
        suspend_entry::<J, L, G>(cx.g, cx.d, cx.log, rows, batch, cx.env.staging)
            .map_err(act::ActError::Frame)?;
        Ok(())
    })
    .map_err(|e| step_error(e, f))
}

/// Answers the entry choice the `Choose` frame above `f` posed: writes
/// `value` into the first staged mark row still waiting (CR 614.1c, 614.12),
/// or, when the controller made no choice (it left the game, CR 800.4a),
/// drops that row.
pub(in crate::control) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    value: Option<u16>,
) -> Result<(), StepError> {
    let Some((row, link)) = pending_mark(cx, f) else {
        return Ok(());
    };
    let Some(value) = value else {
        entry_drop(cx, f, row)?;
        return Ok(());
    };
    let o = Off::at(cx.g.regions().slots.len());
    let at = f.at as usize + o.rows() + 16 * row + 8;
    cx.set(at, 4, u64::from(link) | u64::from(value) << 16)
}
