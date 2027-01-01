//! Excess damage (CR 120.10): the one place that says how much of the damage dealt to a permanent
//! was more than it took to destroy it.
//!
//! [`stage`] runs on each final `DamageDealt` row of a batch, after prevention and replacement
//! (CR 120.4b), and records what the batch dealt its recipient beyond lethal damage: the row
//! `marks::link::EXCESS_DAMAGE` of that permanent holds the excess damage dealt to it this turn,
//! and the event's `c` what this batch added. Its two readers:
//!
//! - [`read`] (`GET` property `EXCESS`): a routine reads it before and after the instruction that
//!   deals the damage, so "the excess damage dealt this way" is the rise (CR 608.2c), and an
//!   earlier resolution of the turn never adds to it;
//! - [`of_batch`]: a trigger on being dealt excess damage hears the batch's own.
//!
//! The excess is read over all the damage of the batch together, less what is lethal: for a
//! creature its toughness less the damage marked on it, or 1 when a source has deathtouch (CR
//! 120.4a, 702.2c), 0 when it has been dealt lethal damage already; for a planeswalker its
//! loyalty; for a battle its defense. A permanent of several of these types counts the greatest.
//!
//! Cost: one bit of the rare-parts word for each damage row (`rare::EXCESS`); the rest only in a
//! program that reads excess damage.

use super::{ReplError, Rows, slot_of};
use crate::exec::SEAT_LIMIT;
use crate::marks::{link, link_value, used_rows};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::chars;
use gx_view::derive::{Buffer, Source};
use gx_view::repl_index::EMPTY;
use gx_view::sba_cand::{counter, counters_in};

/// Stages the record of the final damage row `at` when the batch has dealt its recipient excess
/// damage by now. The results of the row are staged behind it already.
#[cold]
#[inline(never)]
pub(super) fn stage<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    rows: &mut Rows<'_>,
    at: usize,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let Some(ev) = rows.rows().get(at).copied() else {
        return Ok(());
    };
    let batch = of(g, d, rows.rows(), at, ev.b);
    if batch == 0 {
        return Ok(());
    }
    let turn = u32::from(link_value(g, ev.b, link::EXCESS_DAMAGE)).saturating_add(batch);
    let value = turn.min(u32::from(u16::MAX));
    let row = Event::new(K::LinkSet, ev.batch)
        .with_a(ev.b)
        .with_b(u32::from(link::EXCESS_DAMAGE) | value << 16)
        .with_c(batch);
    rows.insert_child(at, row)?;
    rows.set_applied(at + 1, EMPTY)
}

/// The excess damage rows `0..=at` deal `to` together (CR 120.10).
fn of<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    rows: &[Event],
    at: usize,
    to: u32,
) -> u32
where
    G::Derived: Buffer,
{
    use crate::control::combat::ty;
    if to < SEAT_LIMIT {
        return 0;
    }
    // Engine point (CR 120.10): the excess is read over the one source's damage.
    let alone = gx_state::mutant::on("excess-per-source");
    let dealt = |(i, r): &(usize, &Event)| {
        r.kind == K::DamageDealt as u8 && r.b == to && *i <= at && (!alone || *i == at)
    };
    let n = (rows.iter().enumerate().filter(dealt)).fold(0u32, |s, (_, r)| s.saturating_add(r.c()));
    // `damage_results` flags the mark of a source with deathtouch.
    let deathtouch = !gx_state::mutant::on("excess-ignores-deathtouch")
        && (rows.iter()).any(|r| r.kind == K::MarkDamage as u8 && r.a == to && r.flags() & 1 != 0);
    let Some(si) = slot_of(g, to) else { return 0 };
    let Some(ch) = chars::get(&d.view(), si) else {
        return 0;
    };
    let t = chars::types(&ch);
    let r = g.regions();
    let Some(s) = r.slots.get(si) else { return 0 };
    let marked = if gx_state::mutant::on("excess-ignores-marked-damage") {
        0
    } else {
        i64::from(s.damage)
    };
    let lethal = match (i64::from(ch.toughness) - marked).max(0) as u32 {
        left if deathtouch => left.min(1),
        left => left,
    };
    let held = |k| counters_in(r.counter_spill, s, k);
    // Engine point (CR 120.10): only a creature is dealt excess damage.
    let t = match gx_state::mutant::on("excess-of-creatures-only") {
        true => t & ty::CREATURE,
        false => t,
    };
    [
        (ty::CREATURE, lethal),
        (ty::PLANESWALKER, held(counter::LOYALTY)),
        (ty::BATTLE, held(counter::DEFENSE)),
    ]
    .into_iter()
    .filter(|&(k, _)| t & k != 0)
    .map(|(_, takes)| n.saturating_sub(takes))
    .max()
    .unwrap_or(0)
}

/// The excess damage dealt to the recipient of damage row `ri` in its batch (CR 120.10): what the
/// last record of it says.
pub(crate) fn of_batch(rows: &[Event], ri: usize) -> u32 {
    let Some(to) = rows.get(ri).map(|r| r.b) else {
        return 0;
    };
    let is =
        |r: &&Event| r.kind == K::LinkSet as u8 && r.a == to && r.b as u16 == link::EXCESS_DAMAGE;
    rows.iter().rev().find(is).map_or(0, Event::c)
}

/// The excess damage dealt this turn to object `v`, on the battlefield still or gone, or to every
/// permanent together when `v` is a seat (CR 120.10, 608.2h).
#[cold]
#[inline(never)]
pub(crate) fn read<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> u32 {
    if v >= SEAT_LIMIT {
        return u32::from(link_value(g, v, link::EXCESS_DAMAGE));
    }
    let r = g.regions();
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|l| l.link == link::EXCESS_DAMAGE)
        .fold(0, |n, l| n.saturating_add(u32::from(l.value)))
}
