//! `gx-core::act::tally::cast`: spell-cast and combat-damage tallies written
//! beside a batch (`NONCREATURE_SPELLS_CAST`, `INSTANT_SORCERY_SPELLS_CAST`,
//! `CAST_FROM_YARD`, `FREERUNNING_DAMAGE`). Split out of `act/tally.rs`; a
//! behaviour-identical move.

use gx_prog::filter::atom;
use gx_prog::spell::tally::WATCH_FROM;
use gx_prog::subtype_kinds::ty::{CREATURE, INSTANT, SORCERY};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

use super::{Pre, edge, watch_hits_of};
use crate::control::cast::origin::rider;

/// CR 601.2i, 205.2a: counts a committed spell cast in its controller's
/// filtered spell-cast tallies (`NONCREATURE_SPELLS_CAST` when the spell is not
/// a creature, `INSTANT_SORCERY_SPELLS_CAST` when it is an instant or sorcery).
/// Assumes `d` holds fresh `chars`.
pub(super) fn spell<D: Buffer>(d: &D, si: usize, yard: bool, pre: &mut Pre<'_>) {
    let Some(e) = chars::get(&d.view(), si) else {
        return;
    };
    let ty = chars::types(&e);
    let ctl = usize::from(e.controller());
    // CR 601.2a: a spell cast from a graveyard counts for its caster.
    // Wrong engine (point `yard-cast-untallied`): never counted.
    if yard
        && !gx_state::mutant::on("yard-cast-untallied")
        && let Some(c) = pre.cast_yard.get_mut(ctl)
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
    if ty & CREATURE == 0
        && let Some(c) = pre.noncreature_cast.get_mut(ctl)
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
    if ty & (INSTANT | SORCERY) != 0
        && let Some(c) = pre.instant_sorcery_cast.get_mut(ctl)
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}

/// CR 601.2i, 608.2h: counts the spell `obj` in `si` for its caster in each `CAST` watch it
/// passes, as it is now that it is cast from the zone of code `from`. Assumes `d` holds fresh `chars`.
pub(super) fn watch<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    (obj, si, from): (u32, usize, u8),
    pre: &mut Pre<'_>,
) where
    G::Derived: Buffer,
{
    let Some(e) = chars::get(&d.view(), si) else {
        return;
    };
    let slot = g.regions().slots.get(si).copied();
    let by = e.controller();
    let watches = prog.history_watches();
    // CR 702.185a: which cost it was cast for, asked only by a watch that reads it.
    let warp = gx_prog::casting::rider::WARP;
    let warped = watches.iter().any(|w| {
        edge::crossed(w.edge) == edge::CAST && w.filter.reads_stack_fact(atom::stack_fact::WARPED)
    }) && slot.is_some_and(|s| rider::paid(g, prog, &s, obj) == warp)
        && !gx_state::mutant::on("cast-watch-misses-warp");
    let facts = if warped { atom::stack_fact::WARPED } else { 0 };
    let value = u16::try_from(crate::exec::each::spell_value(g, prog, si, &e)).unwrap_or(u16::MAX);
    let row = g.regions().history.get(usize::from(by)).copied();
    let mut count = |k: usize| {
        let held = row.and_then(|r| r.get(usize::from(WATCH_FROM) + k).copied());
        let w = watches.get(k).map_or(edge::CAST, |w| w.edge);
        pre.watched_points(by, k, adds(w, (&e, value), held.unwrap_or(0)));
    };
    // Engine points: the filter is not asked, or no cast counts.
    if gx_state::mutant::on("cast-watch-counts-any-spell") {
        for (k, _) in (watches.iter().enumerate()).filter(|(_, w)| w.edge == edge::CAST) {
            count(k);
        }
        return;
    }
    if gx_state::mutant::on("cast-watch-counts-nothing") {
        return;
    }
    // Engine point (CR 601.2a): wrong, every spell was cast from a hand.
    let from = if gx_state::mutant::on("cast-watch-zone-is-hand") {
        crate::exec::zone_code::HAND
    } else {
        from
    };
    let of = (&e, obj, slot.as_ref(), facts, Some(from));
    watch_hits_of(prog, watches, edge::CAST, of, by, count);
}

/// What the spell `e`, being cast, adds to a row of edge `w` that holds `held` (CR 601.2i): one
/// spell, its mana value (CR 202.3e), what that is over the greatest, or the card types not yet
/// there, whose bits the row has none of. One spell is cast at a time.
fn adds(w: u8, (e, value): (&gx_state::store::d06_layers::ChEntry, u16), held: u16) -> u16 {
    match w {
        // Engine point (CR 202.3): the greatest is read as the total.
        edge::CAST_GREATEST if !gx_state::mutant::on("greatest-cast-is-the-total") => {
            value.saturating_sub(held)
        }
        edge::CAST_VALUES | edge::CAST_GREATEST => value,
        // Engine point (CR 205.2a): a spell counts by its first type alone.
        edge::CAST_TYPES if gx_state::mutant::on("cast-types-first-alone") => {
            let ty = chars::types(e);
            ty.isolate_lowest_one() & !held
        }
        edge::CAST_TYPES => chars::types(e) & !held,
        _ => 1,
    }
}

/// CR 702.173a, 510.2: counts combat damage dealt to a player by `src` for
/// `src`'s controller when `src` is an Assassin (including changeling, CR
/// 702.73a) or a commander (CR 903.3). Assumes `d` holds fresh `chars`.
pub(super) fn freerunning<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    src: u32,
    pre: &mut Pre<'_>,
) where
    G::Derived: Buffer,
{
    let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(src));
    let is_commander = !gx_state::mutant::on("freerunning-ignores-commander")
        && si
            .and_then(|si| g.regions().slots.get(usize::from(si)))
            .is_some_and(chars::is_commander);
    let e = si
        .and_then(|si| chars::get(&d.view(), usize::from(si)))
        .or_else(|| super::super::held_lki(g, None, src));
    let Some(e) = e else {
        return;
    };
    let is_assassin = e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0
        || chars::subtypes(prog, &e)
            .iter()
            .any(|&id| id != 0 && prog.subtype_name(id) == Some("Assassin"));
    if (is_assassin || is_commander)
        && let Some(c) = pre.freerunning.get_mut(usize::from(e.controller()))
    {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}
