//! `gx-core::act::tally::cast`: spell-cast and combat-damage tallies written
//! beside a batch (`NONCREATURE_SPELLS_CAST`, `INSTANT_SORCERY_SPELLS_CAST`,
//! `CAST_FROM_YARD`, `FREERUNNING_DAMAGE`). Split out of `act/tally.rs`; a
//! behaviour-identical move.

use gx_prog::filter::{atom, sig};
use gx_prog::subtype_kinds::ty::{CREATURE, INSTANT, SORCERY};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

use super::{Pre, edge, watch_hits_of};
use crate::control::cast::origin::rider;
use crate::exec::zone_code;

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
    let Some(mut e) = chars::get(&d.view(), si) else {
        return;
    };
    // CR 601.2a: the zone it was cast from, as a cost modifier's filter reads it.
    if from <= zone_code::COMMAND && !gx_state::mutant::on("cast-watch-misses-the-zone") {
        let from = 1u128 << from << sig::CAST_FROM;
        e.signature = (u128::from_le_bytes(e.signature) | from).to_le_bytes();
    }
    let slot = g.regions().slots.get(si).copied();
    let by = e.controller();
    let watches = prog.history_watches();
    // CR 702.185a: which cost it was cast for, asked only by a watch that reads it.
    let warp = gx_prog::casting::rider::WARP;
    let warped = watches
        .iter()
        .any(|w| w.edge == edge::CAST && w.filter.reads_stack_fact(atom::stack_fact::WARPED))
        && slot.is_some_and(|s| rider::paid(g, prog, &s, obj) == warp)
        && !gx_state::mutant::on("cast-watch-misses-warp");
    let facts = if warped { atom::stack_fact::WARPED } else { 0 };
    let mut count = |k: usize| {
        pre.watched(by, k);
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
    let of = (&e, obj, slot.as_ref(), facts);
    watch_hits_of(prog, watches, edge::CAST, of, by, count);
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
