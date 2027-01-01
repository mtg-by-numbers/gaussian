//! Which permanents have dealt damage (CR 120.2a): the mark `marks::link::HAS_DEALT`, which lasts as
//! long as the object does (CR 400.7).
//!
//! [`stage`] runs on each final `DamageDealt` row of a batch, after prevention and replacement (CR
//! 120.4b), and stages the mark behind it, so that both are of one batch and are undone together. The
//! source is marked whoever controls it and whatever abilities it has now; one that is gone, or that is
//! no permanent, has nothing to be marked on. A mark says more only once: what a permanent has dealt
//! already writes nothing. `gx_view::chars::last_attack::dealt` is its one reader.
//!
//! What it dealt *this turn* is a flag of the facts word (`gx_state::facts::DEALT_DAMAGE_THIS_TURN`).
//!
//! Cost: one flag test for each damage row (`side::HAS_DEALT`); the rest only in a program that asks.

use super::{ReplError, Rows, slot_of};
use crate::marks::{link, link_value};
use gx_prog::enter::has_dealt;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, status};
use gx_view::repl_index::EMPTY;

/// `DamageDealt`'s flag of combat damage (CR 510.2).
const COMBAT: u8 = 1;

/// Stages the mark on the source of the final damage row `at`, unless it says as much already.
#[cold]
#[inline(never)]
pub(super) fn stage<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
) -> Result<(), ReplError> {
    let Some(ev) = rows.rows().get(at).copied().filter(|e| e.c() != 0) else {
        return Ok(());
    };
    let n = g.regions().n;
    let there = slot_of(g, ev.a)
        .and_then(|si| g.regions().slots.get(si))
        .is_some_and(|s| s.zone == zone::battlefield(n) && s.status & status::PHASED_OUT == 0);
    if !there {
        return Ok(());
    }
    // One source may deal damage to several at once: the last row of the batch says what it has.
    let own =
        |r: &&Event| r.kind == K::LinkSet as u8 && r.a == ev.a && r.b as u16 == link::HAS_DEALT;
    let staged = rows
        .rows()
        .iter()
        .rev()
        .find(own)
        .map(|r| (r.b >> 16) as u16);
    let had = staged.unwrap_or_else(|| link_value(g, ev.a, link::HAS_DEALT));
    let combat = ev.flags() & COMBAT != 0;
    let now = had | has_dealt::ANY | if combat { has_dealt::COMBAT } else { 0 };
    // Engine point (wrong, CR 120.2a): only combat damage is kept.
    if now == had || !combat && gx_state::mutant::on("only-combat-damage-is-kept") {
        return Ok(());
    }
    let row = Event::new(K::LinkSet, ev.batch)
        .with_a(ev.a)
        .with_b(u32::from(link::HAS_DEALT) | u32::from(now) << 16);
    rows.insert_child(at, row)?;
    rows.set_applied(at + 1, EMPTY)
}
