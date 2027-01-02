//! `gx-core::replace::copy_host`: the first tokens a player creates in a turn, made as copies of the permanent
//! that the replacement's source is attached to (CR 614.1a, 707.2).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplEntry, ReplError, Rows, slot_of};
use crate::act::entering::{changed, copying::new_patch};
use crate::exec::faces::{door, mark};
use gx_prog::spell::tally::TOKENS_CREATED;
use gx_state::event::emit::CE_ADD_MADE;
use gx_state::event::emit::patch::{PatchBody, patch_row};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::ce::part::{Program, copy_val};
use gx_view::chars;
use gx_view::derive::View;
use gx_view::repl_index::routine;

/// Whether `ev` creates a token for a player who has created none this turn, and what is to be copied is there:
/// every token counts, also those made before the source came (CR 614.4).
#[cold]
#[inline(never)]
pub(super) fn first<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    let Some(seat) = super::each_token::creator(ev) else {
        return false;
    };
    let made = crate::exec::tally::read(g, usize::from(seat), TOKENS_CREATED);
    // Engine point (CR 614.1a, wrong): it is asked about every tokens of the turn.
    let none = made == Some(0) || gx_state::mutant::on("first-tokens-every-time");
    none && (!routine::copies_host(e.routine) || host(g, e.source).is_some())
}

/// The slot of the permanent `source` is attached to.
fn host<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> Option<usize> {
    let si = slot_of(g, source)?;
    let at = g.regions().slots.get(si)?.attached;
    super::source::on_battlefield(g, at)
        .then(|| slot_of(g, at))
        .flatten()
}

/// The copiable values of the permanent that the source in slot `si` is attached to, as a token made as a copy
/// of it has them (CR 707.2); 0 for none. When the token needs a face mark of its own (a double-faced card that is
/// a copy, or a copy of one; CR 707.8a), the row that makes it joins the batch, last: it moves no row that phase 1
/// still has to look at, and [`first_of_all`] puts it before the creations.
#[cold]
#[inline(never)]
pub(super) fn value<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    si: usize,
) -> Result<u32, ReplError> {
    let at = g.regions().slots.get(si).map_or(0, |s| s.attached);
    let Some(e) = slot_of(g, at).and_then(|h| chars::get(ch, h)) else {
        return Ok(0);
    };
    let v = door::copy(prog, e.copy);
    // Engine point (CR 707.2, wrong): a face-down host is no permanent to copy.
    if copy_val::card(v) == 0 && gx_state::mutant::on("face-down-host-not-copied") {
        return Ok(0);
    }
    let template = mark::face_mark(prog, g.regions().patches, &e);
    // Engine point (CR 707.8a, wrong): the token has the faces of the card that was copied.
    if template == 0 || gx_state::mutant::on("host-copy-faces-forgotten") {
        return Ok(v);
    }
    let id = new_patch(g, rows)?;
    let body = PatchBody {
        parent: copy_val::patch(v),
        template,
        size: None,
    };
    let batch = rows.rows().first().map_or(0, |r| r.batch);
    let row = Event::new(K::PatchAdd, batch)
        .with_b(patch_row(&body))
        .with_c(u32::from(id))
        .with_flags(CE_ADD_MADE);
    rows.insert_final(rows.n - 1, row)?;
    rows.result |= super::result::HAS_PATCH;
    Ok(copy_val::pack(copy_val::card(v), copy_val::face(v), id))
}

/// Puts the patches made by [`value`] before what is made with them: phase 1 is done with the batch.
pub(super) fn first_of_all(rows: &mut Rows<'_>) {
    for i in 1..rows.n {
        if (rows.rows().get(i)).is_some_and(|r| r.kind == K::PatchAdd as u8 && changed::whole(r)) {
            for t in rows.ev.get_mut(..=i).into_iter() {
                t.rotate_right(1);
            }
            for t in rows.applied.get_mut(..=i).into_iter() {
                t.rotate_right(1);
            }
        }
    }
}
