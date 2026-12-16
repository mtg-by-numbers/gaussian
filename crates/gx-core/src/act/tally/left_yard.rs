//! `gx-core::act::tally::left_yard`: the cards-left-graveyard tally (CR 404.1,
//! 603.10a, 500.4; `LEFT_GRAVEYARD`, id 27), written when read.

use super::{EmitStore, Pre, zone};
use gx_state::event::{Event, SEAT_NONE};

const NOT_CARD: u16 = zone::status::TOKEN | zone::status::COPY;

/// CR 404.1, 603.10a: a card moved out of a graveyard counts once for that
/// graveyard's owner; tokens and copies are not cards (CR 108.2b, 111.7).
#[cold]
#[inline(never)]
pub(super) fn on_move<G: EmitStore>(
    g: &mut G,
    ev: &Event,
    (si, from, to): (usize, u8, u8),
    pre: &mut Pre<'_>,
) {
    let n = g.regions().n;
    if to == from
        || zone::kind(from, n) != zone::ZoneKind::Graveyard
        || gx_state::mutant::on("left-yard-untallied")
    {
        return;
    }
    let Some(s) = g.regions().slots.get(si) else {
        return;
    };
    if s.status & NOT_CARD != 0 && !gx_state::mutant::on("left-yard-counts-tokens") {
        return;
    }
    let own = if gx_state::mutant::on("left-yard-reads-mover") {
        usize::from(if ev.seat() != SEAT_NONE {
            ev.seat()
        } else {
            g.regions().turn_plan.active
        })
    } else {
        usize::from(from) / 3
    };
    if let Some(c) = pre.left_yard.get_mut(own) {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}

/// CR 601.2a, 601.2i, 734.1: a committed spell cast from a graveyard (never an
/// undone cast) counts once for the graveyard's owner (CR 400.3, 404.1).
#[cold]
#[inline(never)]
pub(super) fn on_cast<G: EmitStore>(g: &mut G, ev: &Event, si: usize, pre: &mut Pre<'_>) {
    if ev.cause != crate::exec::zone_code::GRAVEYARD || gx_state::mutant::on("left-yard-skips-cast")
    {
        return;
    }
    let Some(s) = g
        .regions()
        .slots
        .get(si)
        .filter(|s| s.status & NOT_CARD == 0)
    else {
        return;
    };
    if let Some(c) = pre.left_yard.get_mut(usize::from(s.owner())) {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}
