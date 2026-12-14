//! A day and night face as it enters (CR 702.145b, 702.145d, 702.145g,
//! 614.1c): the move that makes the permanent also takes the back face when
//! it is night and a daybound card comes in, and names day or night when the
//! game has neither. One batch, so nothing sees the permanent in the wrong
//! face. The turn-over after that is the immediate check of
//! `control::daynight`.
//!
//! Cost: nothing for a face without the keyword.

use gx_prog::enter::bound;
use gx_state::event::emit::enter_face;
use gx_state::event::emit::face_change::{self, day_night};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;

use super::insert;
use crate::replace::{ReplError, Rows};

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
    // A move that already names a face (a put that enters transformed) keeps it.
    if now == day_night::NIGHT
        && kw == bound::DAY
        && ev.cause != Cause::Create as u8
        && ev.b & (enter_face::FACE | enter_face::TRANSFORMED) == 0
        && !gx_state::mutant::on("daybound-enters-front-at-night")
    {
        ev.b |= enter_face::TRANSFORMED | 1;
    }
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
