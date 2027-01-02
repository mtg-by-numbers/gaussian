//! Regeneration shield replacement (CR 614.8, 701.19; 07 "Shields"): replaces
//! destruction (`ZoneMove` cause `Destroy`) of the shield's recipient with
//! `Tap`, `ClearDamage`, `RemoveFromCombat` (when the object is an attacking
//! or blocking creature in combat that the batch has not already removed), and
//! `ShieldUse`. A static ability that regenerates (an entry with no shield
//! row, CR 701.19b) replaces each destruction the same way and stages no
//! `ShieldUse`: nothing is used up.

use super::{Event, K, ReplEntry, ReplError, Rows, owner_of, result, routine, slot_of};
use crate::marks::done;
use gx_state::event::EmitStore;
use gx_state::event::emit::{NO_COLLECT, NO_REGEN, combat_role};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Source, View};

/// Whether entry `e` may apply to `ev` as far as regeneration goes: false
/// only for an entry that regenerates and a destruction marked "can't be
/// regenerated" (`ZoneMove` cause `Destroy` with [`NO_REGEN`]), or one of a
/// permanent that can't be regenerated this turn ([`done::CANT_REGENERATE`]).
/// No shield replaces either; it stays, unused (CR 701.19c).
#[inline(always)]
pub(super) fn shield_may_apply<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    if routine::form(e.routine) == routine::REGENERATE
        && e.shield == gx_view::repl_index::NIL
        && gx_state::mutant::on("static-regeneration-ignored")
    {
        // The wrong engine: only a shield regenerates (CR 701.19b broken).
        return false;
    }
    routine::form(e.routine) != routine::REGENERATE
        || ev.event_kind() != Some(K::ZoneMove)
        || ev.cause != Cause::Destroy as u8
        || (ev.flags() & NO_REGEN == 0 || gx_state::mutant::on("no-regen-shield-applies"))
            && (!done::has(g, ev.a, done::CANT_REGENERATE)
                || gx_state::mutant::on("regeneration-ban-unread"))
}

/// Whether `obj` is an attacking or blocking combatant in the combat table that
/// this batch has not removed yet (CR 701.19a; `RemoveFromCombat` rejects a
/// non-combatant, so a second regeneration in one batch stages none).
fn in_combat<G: EmitStore + ?Sized>(g: &mut G, rows: &Rows<'_>, obj: u32) -> bool {
    let staged = rows
        .ev
        .get(..rows.n)
        .unwrap_or(&[])
        .iter()
        .any(|e| e.event_kind() == Some(K::RemoveFromCombat) && e.a == obj);
    if staged {
        return false;
    }
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let r = g.regions();
    let n = crate::control::combat::rows(r.combat).min(r.combatants.len());
    r.combatants.get(..n).is_some_and(|rows| {
        rows.iter().any(|c| {
            c.obj != 0
                && ObjRef::from_u32(c.obj).slot as usize == si
                && matches!(
                    c.flags & combat_role::MASK,
                    combat_role::ATTACKER | combat_role::BLOCKER
                )
        })
    })
}

/// Whether `obj` is already tapped when its shield applies (CR 701.26a): a
/// permanent that is tapped cannot become tapped again, so no `Tap` row is
/// staged for it. True when its slot's status is tapped, or when an earlier row
/// of this batch tapped it (a first regeneration in the same batch).
fn tapped<G: EmitStore + ?Sized>(g: &mut G, rows: &Rows<'_>, at: usize, obj: u32) -> bool {
    let staged = rows
        .ev
        .get(..at)
        .unwrap_or(&[])
        .iter()
        .any(|e| e.event_kind() == Some(K::Tap) && e.a == obj);
    staged
        || slot_of(g, obj).is_some_and(|si| {
            g.regions()
                .slots
                .get(si)
                .is_some_and(|s| s.status & gx_state::zone::status::TAPPED != 0)
        })
}

/// Applies regeneration shield entry `e` to destruction row `at` (CR 614.8,
/// 701.19a): replaces the `ZoneMove` in place with `Tap` (or, for an
/// already-tapped permanent, with `ClearDamage`), `ClearDamage` (`b = 0`, all
/// damage), `RemoveFromCombat` (if attacking or blocking and not already
/// removed), and `ShieldUse` (`a` = the shield's source, `c` = the shield row,
/// `b = 1`).
#[cold]
#[inline(never)]
pub(super) fn apply<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let obj = ev.a;
    let batch = ev.batch;
    let shield_src = g
        .facts()
        .shields
        .get(usize::from(e.shield))
        .map_or(0, |s| s.source);
    let tapped = tapped(g, rows, at, obj);

    if let Some(r) = rows.ev.get_mut(at) {
        *r = if tapped {
            Event::new(K::ClearDamage, batch).with_a(obj)
        } else {
            Event::tap(batch, obj)
        };
    }
    let mut pos = at;
    if !tapped {
        rows.insert_child(pos, Event::new(K::ClearDamage, batch).with_a(obj))?;
        pos += 1;
    }
    if in_combat(g, rows, obj) {
        rows.insert_child(pos, Event::new(K::RemoveFromCombat, batch).with_a(obj))?;
        pos += 1;
    }
    // Engine point (CR 614.8): the destruction is not replaced; it follows
    // regeneration's actions, as if "instead" were not implied.
    if gx_state::mutant::on("regeneration-keeps-destruction") {
        rows.insert_child(pos, ev)?;
        pos += 1;
    }
    // CR 701.19b: a static regeneration has no shield to use up.
    if e.shield == gx_view::repl_index::NIL {
        return Ok(result::INSTEAD);
    }
    let shield_use = Event::new(K::ShieldUse, batch)
        .with_a(shield_src)
        .with_c(u32::from(e.shield))
        .with_b(1);
    rows.insert_child(pos, shield_use)?;
    Ok(result::INSTEAD)
}

/// Applies umbra armor entry `e` to destruction row `at` (CR 702.89a, 702.89b,
/// 614.1a): replaces the `ZoneMove` in place with `ClearDamage` (`b = 0`, all
/// damage) on the enchanted permanent, and stages a `ZoneMove` (`Cause::Destroy`)
/// on the source Aura to its owner's graveyard unless the Aura is
/// indestructible (CR 702.12b) or already moving in this batch (CR 702.89b).
/// Unlike regeneration, it neither taps the permanent nor removes it from combat.
#[cold]
#[inline(never)]
pub(super) fn apply_umbra<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let host = ev.a;
    let batch = ev.batch;
    let aura = e.source;
    if let Some(r) = rows.ev.get_mut(at) {
        *r = Event::new(K::ClearDamage, batch).with_a(host);
    }
    if gx_state::mutant::on("umbra-armor-keeps-aura") {
        return Ok(result::INSTEAD);
    }
    let aura_moving = rows
        .rows()
        .iter()
        .any(|r| r.event_kind() == Some(K::ZoneMove) && r.a == aura);
    let aura_indestructible = slot_of(g, aura)
        .and_then(|si| gx_view::chars::get(ch, si))
        .is_some_and(|c| gx_view::chars::has(&c, gx_view::chars::kw::INDESTRUCTIBLE));
    if !aura_moving
        && !aura_indestructible
        && let Some(owner) = owner_of(g, aura)
    {
        let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        // CR 702.89a, 608.2c: destroying the Aura is the replacement's own
        // move, not an original member of a collecting `MOVE_SET` batch.
        let flags = if gx_state::mutant::on("umbra-aura-counted-in-batch") {
            0
        } else {
            NO_COLLECT
        };
        let destroy_aura = Event::zone_move(batch, aura, to, Cause::Destroy).with_flags(flags);
        rows.insert_child(at, destroy_aura)?;
    }
    Ok(result::INSTEAD)
}
