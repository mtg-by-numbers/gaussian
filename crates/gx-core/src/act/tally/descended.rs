//! `gx-core::act::tally::descended`: the descended tally (CR 700.11;
//! `DESCENDED`, id 18), written for a program that reads it.

use super::{EmitStore, Pre, zone};
use gx_prog::subtype_kinds::ty::{ARTIFACT, BATTLE, CREATURE, ENCHANTMENT, LAND, PLANESWALKER};

/// Card types a permanent card has on its printed front (CR 110.4, 700.11).
const PERMANENT_TYPES: u16 = ARTIFACT | BATTLE | CREATURE | ENCHANTMENT | LAND | PLANESWALKER;

/// CR 700.11: a card whose printed front is a permanent card, put into a
/// graveyard from another zone, counts for the graveyard's owner. A token or
/// a copy is no card (CR 111.7, 707.10).
pub(super) fn tally<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (si, from, to): (usize, u8, u8),
    pre: &mut Pre<'_>,
) {
    let n = g.regions().n;
    if to == from || zone::kind(to, n) != zone::ZoneKind::Graveyard {
        return;
    }
    // Engine point: only a death (battlefield to graveyard) is counted.
    if gx_state::mutant::on("descended-only-from-battlefield") && from != zone::battlefield(n) {
        return;
    }
    let Some(s) = g.regions().slots.get(si) else {
        return;
    };
    // Engine point: a token is counted as a card.
    let not_card = s.status & (zone::status::TOKEN | zone::status::COPY) != 0
        && !gx_state::mutant::on("descended-counts-tokens");
    if not_card || prog.face(s.card, 0).types & PERMANENT_TYPES == 0 {
        return;
    }
    // A graveyard zone `3 * seat + 2` is its owner's (CR 404.1).
    if let Some(c) = pre.descended.get_mut(usize::from(to) / 3) {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}
