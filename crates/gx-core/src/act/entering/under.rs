//! `gx-core::act::entering::under`: "this permanent enters under the control of an opponent of your
//! choice" (CR 614.1c, 616.1b, 614.12, 110.2).
//!
//! A face whose [`Entry::flags`](gx_prog::enter::Entry::flags) say so stages one
//! [`ENTERS_UNDER_LINK`](crate::chosen::ENTERS_UNDER_LINK) mark behind its move and nothing else, like
//! "may enter as a copy" ([`super::copying`]), and goes before it: who controls the permanent as it
//! enters is settled first (CR 616.1b), since everything that looks at an entering permanent looks at it
//! as it would exist on the battlefield (CR 614.12). The player who would control it chooses; one
//! opponent is no choice. The answer goes into the move itself ([`zone::with_under`]), then the rest of
//! the entry and what other permanents do to it are staged for that controller. Who owns the card, or
//! created the token, does not change.

use gx_state::event::{Event, EventKind as K};
use gx_state::zone;

use super::{chosen, insert};
use crate::chosen::ENTERS_UNDER_LINK;
use crate::replace::{ReplError, Rows};

/// Stages the question at `at`, behind the move that makes `me`.
#[cold]
pub(super) fn stage_mark(
    rows: &mut Rows<'_>,
    at: usize,
    (batch, me): (u16, u32),
) -> Result<usize, ReplError> {
    insert(rows, at, chosen::mark_row(batch, me, ENTERS_UNDER_LINK))?;
    Ok(at + 1)
}

/// The player the answered mark `ev` names; `None` for any other row.
pub(super) fn answered(ev: &Event) -> Option<u8> {
    (chosen::link_of(ev) == Some(ENTERS_UNDER_LINK) && !chosen::pending(ev))
        .then_some((ev.b >> 16) as u8)
}

/// The move `mv` onto the battlefield, under `seat`.
pub(super) fn named(mv: &Event, seat: u8) -> Event {
    debug_assert!(mv.event_kind() == Some(K::ZoneMove));
    // Engine point (CR 616.1b, wrong): the permanent stays with the player who chose.
    if gx_state::mutant::on("enters-under-chooser") {
        return *mv;
    }
    mv.with_c(zone::with_under(mv.c(), seat))
}
