//! A day and night face as it enters (CR 702.145b, 702.145d, 702.145g,
//! 614.1c): the move that makes the permanent also takes the back face when
//! it is night and a daybound card comes in ([`entering`], before any other
//! entry replacement reads it, CR 616.1d), and names day or night when the
//! game has neither ([`rows`]). One batch, so nothing sees the permanent in the wrong
//! face. The turn-over after that is the immediate check of
//! `control::daynight`.
//!
//! Cost: nothing for a face without the keyword.

use gx_prog::enter::{Entry, bound};
use gx_state::event::emit::enter_face;
use gx_state::event::emit::face_change::{self, day_night};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;

use super::{insert, own};
use crate::replace::{ReplError, Rows};
use gx_view::derive::Program;

/// The move at row `i` of `rows`, its slot and its own entry, if it puts an
/// object with an entry or entering grants onto the battlefield
/// ([`own::entering_move`]). A daybound card at night first takes its back
/// face on the move, so the entry and the grants of that face are the ones
/// that apply (CR 616.1d, 616.1f, 702.145b, 614.12).
pub(super) fn entering<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    i: usize,
    (entries, grants): (bool, bool),
) -> Result<Option<(Event, usize, Option<Entry>)>, ReplError> {
    let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
    let Some((si, e)) = own::entering_move(g, prog, rows.rows(), &ev, entries, grants) else {
        return Ok(None);
    };
    let kw = e.as_ref().map_or(0, |e| e.bound & bound::KEYWORDS);
    // Engine point (CR 616.1d, wrong): the back face is taken only after the
    // front face's entry and the grants that match it.
    if kw == 0 || gx_state::mutant::on("daybound-turns-after-entry") {
        return Ok(Some((ev, si, e)));
    }
    let now = g.regions().header.day_night;
    let Some(row) = rows.ev.get_mut(i) else {
        return Ok(Some((ev, si, e)));
    };
    if !night_face(row, now, kw) {
        return Ok(Some((ev, si, e)));
    }
    let ev = *row;
    Ok(own::entering_move(g, prog, rows.rows(), &ev, entries, grants).map(|(si, e)| (ev, si, e)))
}

/// Puts the back face on move `ev` of a face with keyword `kw` when it is
/// night (CR 702.145b); returns whether it did. A move that already names a
/// face (a put that enters transformed) keeps it.
fn night_face(ev: &mut Event, now: u8, kw: u8) -> bool {
    let turns = now == day_night::NIGHT
        && kw == bound::DAY
        && ev.cause != Cause::Create as u8
        && ev.b & (enter_face::FACE | enter_face::TRANSFORMED) == 0
        && !gx_state::mutant::on("daybound-enters-front-at-night");
    if turns {
        ev.b |= enter_face::TRANSFORMED | 1;
    }
    turns
}

/// Rewrites the move at row `i` of `rows` for a face with keyword `kw`
/// ([`bound`]) and returns the index after the rows it adds at `at`.
#[cold]
#[inline(never)]
pub(super) fn rows<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (i, mut at, bits): (usize, usize, u8),
) -> Result<usize, ReplError> {
    let now = g.regions().header.day_night;
    let kw = bits & bound::KEYWORDS;
    let Some(ev) = rows.ev.get_mut(i) else {
        return Ok(at);
    };
    let batch = ev.batch;
    // Already turned by `entering`, except under its engine point.
    night_face(ev, now, kw);
    // The first such permanent names the designation (daybound: day, nightbound: night).
    let named = rows
        .rows()
        .iter()
        .any(|r| r.kind == K::SetFace as u8 && r.cause == face_change::DAY_NIGHT);
    if now == day_night::NEITHER && !named && !gx_state::mutant::on("first-daybound-leaves-neither")
    {
        let to = if kw == bound::DAY || (kw == 0 && bits & bound::NEITHER_DAY != 0) {
            day_night::DAY
        } else {
            day_night::NIGHT
        };
        let ev = Event::new(K::SetFace, batch)
            .with_c(u32::from(to))
            .with_cause(face_change::DAY_NIGHT);
        insert(rows, at, ev)?;
        at += 1;
    }
    Ok(at)
}
