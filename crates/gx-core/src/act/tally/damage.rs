//! `gx-core::act::tally::damage`: the watches of damage dealt to a player (CR 120.3, 510.2;
//! `edge::COMBAT_DAMAGE`, `edge::NONCOMBAT_DAMAGE`).
//!
//! The row is of damage dealt, so what was prevented or replaced is not in it (CR 120.6, 615.1), and
//! damage dealt as poison counters is (CR 120.3b); a loss of life is another row.

use super::{ActError, COMBAT_FLAG, Pre, edge, watch_hits};
use crate::replace::ReplError;
use gx_prog::filter::Filter;
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

/// Counts the points of the `DamageDealt` row `ev`, dealt to a player, for that player in each
/// watch of its kind whose filter the source passes, as it is now or last existed (CR 608.2h).
#[cold]
#[inline(never)]
pub(super) fn watch<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let combat = ev.flags() & COMBAT_FLAG != 0;
    let what = if combat {
        edge::COMBAT_DAMAGE
    } else {
        edge::NONCOMBAT_DAMAGE
    };
    let watches = pcx.prog.history_watches();
    if watches.iter().all(|w| w.edge != what) {
        return Ok(());
    }
    let (victim, n) = (ev.b as u8, ev.c().min(u32::from(u16::MAX)) as u16);
    // Engine point: the source is not asked about.
    let any = gx_state::mutant::on("damage-watch-counts-any-source");
    let free = |f: &Filter| any || *f == Filter::ANY;
    for (k, w) in watches.iter().enumerate() {
        if w.edge == what && free(&w.filter) {
            pre.watched_points(victim, k, n);
        }
    }
    if watches.iter().all(|w| w.edge != what || free(&w.filter)) {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a)).map(usize::from);
    let live = si.and_then(|si| chars::get(&d.view(), si));
    let Some(e) = live.or_else(|| super::super::held_lki(g, None, ev.a)) else {
        return Ok(());
    };
    let slot = si.and_then(|si| g.regions().slots.get(si));
    let by = e.controller();
    watch_hits(pcx.prog, watches, what, (&e, ev.a, slot), by, |k| {
        if watches.get(k).is_some_and(|w| !free(&w.filter)) {
            pre.watched_points(victim, k, n);
        }
    });
    Ok(())
}
