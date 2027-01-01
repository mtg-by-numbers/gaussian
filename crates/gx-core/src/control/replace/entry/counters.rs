//! `gx-core::control::replace::entry::counters`: which kind of counter a permanent enters with, of the
//! two or three its own text offers (CR 614.1c, 614.12a, 122.1).
//!
//! The mark holds the kinds in its operand, and one counter of each is staged with it. It is asked before
//! phase 1 runs on the entering, so whatever adds or doubles counters meets the kind that was chosen
//! (CR 616.1). The answer is the place of a kind in the list: the kind it enters with, or with
//! [`crate::chosen::ALL_BUT`] the one it goes without. The counters not taken go, and the mark with them.
//!
//! Design: [07-replacement.md](../../../../../../docs/hld/07-replacement.md).

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, act, load, step_error};
use super::{frame_row, pending_mark, put_back};
use crate::chosen::{ALL_BUT, COUNTER_CHOICE_LINK};
use crate::replace::{self as repl, Rows, result};

/// The kinds of counter that mark `ev` offers, 0 for none.
fn kinds(ev: &Event) -> [u8; 3] {
    let [a, b, c, _] = ev.c().to_le_bytes();
    [a, b, c]
}

/// The number of kinds the question of `f` offers, `None` when it asks something else.
pub(in crate::control) fn options<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    let (row, link) = pending_mark(cx, f)?;
    if link != COUNTER_CHOICE_LINK {
        return None;
    }
    let ev = frame_row(cx, f, &Off::at(G::SLOTS), row);
    Some(kinds(&ev).iter().filter(|&&k| k != 0).count() as u8)
}

/// Settles the mark at `row` of `f` with the kind at place `value` of its list.
pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: u16,
) -> Result<(), StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = settle_with(cx, f, (row, value), &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn settle_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, value): (usize, u16),
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let at = load(cx, f, rows)?;
    let mark = *rows.rows().get(row).ok_or(StepError::BadFrame(f.at))?;
    let but = mark.flags() & ALL_BUT != 0;
    for (i, k) in kinds(&mark).into_iter().enumerate() {
        // Engine point (CR 614.12a): wrong, it enters with a counter of every kind.
        if k != 0
            && (i == usize::from(value)) == but
            && !gx_state::mutant::on("counter-choice-keeps-all")
        {
            one_less(rows, (row, mark.a), k);
        }
    }
    // While the own effects of the batch wait for the order the answered mark stays, so that phase 1
    // does not ask again; `chosen::settled` takes it out (CR 614.5).
    if rows.result & result::OWN_DEFERRED == 0 {
        rows.remove(row);
    } else if let Some(m) = rows.ev.get_mut(row) {
        *m = m.with_b(u32::from(m.b as u16) | u32::from(value) << 16);
    }
    put_back(cx, f, rows, at, false)
}

/// Takes one counter of `kind` off what `me` enters with, in the rows after `row`.
fn one_less(rows: &mut Rows<'_>, (row, me): (usize, u32), kind: u8) {
    let is = |e: &Event| {
        e.event_kind() == Some(K::AddCounters) && e.a == me && e.c() & 0xff == u32::from(kind)
    };
    let Some(i) = (row + 1..rows.rows().len()).find(|&i| rows.rows().get(i).is_some_and(is)) else {
        return;
    };
    match rows.ev.get_mut(i) {
        Some(e) if e.c() >> 8 > 1 => *e = e.with_c(e.c() - (1 << 8)),
        _ => rows.remove(i),
    }
}
