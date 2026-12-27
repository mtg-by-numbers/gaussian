//! `gx-core::act::tally::moved`: the watches of what moved a card or a permanent (CR 400.7):
//! `gx_prog::spell::tally::edge::DISCARDED` and `SACRIFICED`,
//! and `PUT_INTO_GRAVEYARD`, read once the batch is written ([`to_graveyard`]). One look at each `ZoneMove` row of a batch, and
//! none in a program that watches no such edge.

use gx_state::event::{EmitStore, Event};
use gx_state::zone::{self, Cause, ZoneKind};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::{ActError, Pre, ReplError, edge, watch_hits};

/// Counts batch row `i`, the move `ev` of slot `si` between two zones, in the watches of its edge:
/// now, or for a card that a graveyard gets once the batch is written.
pub(super) fn watch<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (i, ev, si, from, to): (usize, &Event, usize, u8, u8),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if pcx.prog.history_watches().is_empty() {
        return Ok(());
    }
    scan(g, d, pcx, (ev, si), pulled, pre)?;
    if to_graveyard(g, pcx.prog, (si, from, to)) {
        pre.read_after(i);
    }
    Ok(())
}

/// Counts the object in slot `si`, that `ev` moves, in each watch of the move's edge it passes,
/// as it is before the batch (CR 608.2h).
fn scan<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (ev, si): (&Event, usize),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let watches = pcx.prog.history_watches();
    let what = match Cause::from_u8(ev.cause) {
        Some(Cause::Discard) => edge::DISCARDED,
        Some(Cause::Sacrifice) => edge::SACRIFICED,
        _ => return Ok(()),
    };
    if !watches.iter().any(|w| w.edge == what) || gx_state::mutant::on("move-watch-counts-nothing")
    {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    let active = g.regions().turn_plan.active;
    let Some(slot) = g.regions().slots.get(si) else {
        return Ok(());
    };
    let Some(e) = chars::get(&d.view(), si) else {
        return Ok(());
    };
    // CR 701.9a, 701.21a: a player discards a card of their own hand and sacrifices a permanent
    // they control.
    let by = if gx_state::mutant::on("move-watch-counts-for-the-active-player") {
        active
    } else if what == edge::SACRIFICED && !gx_state::mutant::on("sacrifice-watch-reads-owner") {
        e.controller()
    } else {
        slot.owner()
    };
    watch_hits(pcx.prog, watches, what, (&e, ev.a, Some(slot)), by, |k| {
        pre.watched(by, k);
    });
    Ok(())
}

/// CR 404.1, 111.7, 707.10: whether row `ev` moves the card in slot `si` from zone `from` into a
/// graveyard `to` and a watch asks for one, so that [`super::write_watches`] reads it there.
fn to_graveyard<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (si, from, to): (usize, u8, u8),
) -> bool {
    let n = g.regions().n;
    if from == to
        || zone::kind(to, n) != ZoneKind::Graveyard
        || !prog
            .history_watches()
            .iter()
            .any(|w| w.edge == edge::PUT_INTO_GRAVEYARD)
        || gx_state::mutant::on("graveyard-watch-reads-deaths-only") && from != zone::battlefield(n)
    {
        return false;
    }
    let not_card = zone::status::TOKEN | zone::status::COPY;
    g.regions().slots.get(si).is_some_and(|s| {
        s.status & not_card == 0 || gx_state::mutant::on("graveyard-watch-counts-tokens")
    })
}
