//! Inherent triggered abilities of the designations (CR 726.2, 727.2):
//! sourceless, controlled by the seat that held the designation when they
//! triggered (an exception to CR 113.8).
//!
//! Built:
//! - Monarch end-step draw (CR 726.2): "At the beginning of the monarch's end
//!   step, that player draws a card."
//! - Monarch combat-damage steal (CR 726.2): "Whenever a creature deals combat
//!   damage to the monarch, its controller becomes the monarch."
//! - Initiative combat-damage steal (CR 727.2): "Whenever one or more creatures
//!   a player controls deal combat damage to the player who has the initiative,
//!   the controller of those creatures takes the initiative."
//!
//! The initiative's two venture triggers (CR 727.2) need dungeon machinery
//! (CR 309, 701.49), which does not exist yet.

use super::*;
use gx_state::event::designation;

/// The `ability` word of the monarch's end-step draw: a stub index no card
/// definition uses (`ABILITY_RECORD` clear, so it is never read as a routine).
pub const MONARCH_DRAW: u16 = 0x7F01;

/// Base `ability` word of the monarch's combat-damage trigger (`0x7F10..=0x7F17`,
/// low 3 bits hold the attacking creature's controller seat).
pub const MONARCH_STEAL_BASE: u16 = 0x7F10;

/// Base `ability` word of the initiative's combat-damage trigger
/// (`0x7F20..=0x7F27`, low 3 bits hold the attacking creatures' controller seat).
pub const INITIATIVE_STEAL_BASE: u16 = 0x7F20;

/// Mask for matching `MONARCH_STEAL_BASE` / `INITIATIVE_STEAL_BASE`.
pub const STEAL_MASK: u16 = 0xFFF8;

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2).
const COMBAT_FLAG: u8 = 1;

/// Bit mask of designations with an inherent combat-damage trigger.
const COMBAT_MASK: u8 = (1 << designation::MONARCH) | (1 << designation::INITIATIVE);

/// Whether `seat` holds designation `id` (CR 726.1, 727.1).
fn holds<G: EmitStore + ?Sized>(g: &mut G, seat: u8, id: u8) -> bool {
    g.regions()
        .seats
        .get(usize::from(seat))
        .is_some_and(|s| s.designations & (1 << id) != 0)
}

/// Emits one sourceless pending trigger for `controller` with `ability` in `batch`.
fn pend_inherent<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    controller: u8,
    ability: u16,
    batch: u16,
) -> Result<(), TrigError> {
    let p = Pending {
        source: 0,
        subject: 0,
        ability,
        amount: 0,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller,
        flags: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(())
}

/// The beginning of `seat`'s end step (CR 513.1, 726.2): when the active seat
/// is the monarch, "that player draws a card" pends, sourceless, for it.
/// One `TriggerPend` in a batch of its own; nothing when it is not.
pub fn monarch_end_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
) -> Result<bool, TrigError> {
    if !holds(g, seat, designation::MONARCH) {
        return Ok(false);
    }
    let batch = next_batch(g)?;
    pend_inherent::<J, L, G>(g, d, log, seat, MONARCH_DRAW, batch)?;
    Ok(true)
}

/// Whether `rows` holds combat damage dealt to a seat holding the monarch or
/// the initiative (CR 726.2, 727.2). Called only for batches that went through
/// phase 1, so it adds zero work to non-damage fast paths and reads a seat
/// byte only when combat damage hits a player.
pub fn has_combat_damage<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> bool {
    let seats = g.regions().seats;
    rows.iter().any(|ev| {
        ev.event_kind() == Some(K::DamageDealt)
            && ev.flags() & COMBAT_FLAG != 0
            && ev.c() > 0
            && ev.b < crate::exec::SEAT_LIMIT
            && seats
                .get(ev.b as usize)
                .is_some_and(|s| s.designations & COMBAT_MASK != 0)
    })
}

/// Observes combat damage in `rows` for the monarch's and initiative's inherent
/// triggered abilities (CR 726.2, 727.2). Assumes `d` holds fresh `chars`
/// (pulled by phase 4's `after_write`).
///
/// - Monarch (726.2): "Whenever a creature deals combat damage to the monarch,
///   its controller becomes the monarch" — one trigger per creature.
/// - Initiative (727.2): "Whenever one or more creatures a player controls deal
///   combat damage to the player who has the initiative, the controller of
///   those creatures takes the initiative" — one trigger per attacking
///   controller per batch.
pub fn combat_damage<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let mut init_seen: u8 = 0;
    for ev in rows {
        if ev.event_kind() != Some(K::DamageDealt)
            || ev.flags() & COMBAT_FLAG == 0
            || ev.c() == 0
            || ev.b >= crate::exec::SEAT_LIMIT
        {
            continue;
        }
        let victim = ev.b as u8;
        let desig = g
            .regions()
            .seats
            .get(usize::from(victim))
            .map_or(0, |s| s.designations);
        if desig & COMBAT_MASK == 0 {
            continue;
        }
        let attacker_ctl = {
            let v = d.view();
            let ch = slot_of(g, ev.a)
                .and_then(|si| chars::get(&v, si))
                .or_else(|| crate::act::held_source_lki(g, ev.a));
            match ch {
                Some(c) if chars::types(&c) & trig_index::TYPE_CREATURE != 0 => c.controller(),
                _ => continue,
            }
        };
        if attacker_ctl >= 8 {
            continue;
        }
        if desig & (1 << designation::MONARCH) != 0 {
            pend_inherent::<J, L, G>(
                g,
                d,
                log,
                victim,
                MONARCH_STEAL_BASE | u16::from(attacker_ctl),
                batch,
            )?;
        }
        if desig & (1 << designation::INITIATIVE) != 0 && init_seen & (1 << attacker_ctl) == 0 {
            init_seen |= 1 << attacker_ctl;
            pend_inherent::<J, L, G>(
                g,
                d,
                log,
                victim,
                INITIATIVE_STEAL_BASE | u16::from(attacker_ctl),
                batch,
            )?;
        }
    }
    Ok(())
}

/// Stages the proposed events of a sourceless inherent triggered ability on
/// the stack (CR 726.2, 727.2), returning how many events were written to `out`.
pub(super) fn resolve_effect(
    seats: &[gx_state::store::d01_store_identity_zones::Seat],
    n: usize,
    left: u8,
    ctl: u8,
    ability: u16,
    out: &mut [Event],
) -> usize {
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(x) = out.get_mut(k) {
            *x = e;
            k += 1;
        }
    };
    if ability == MONARCH_DRAW {
        put(Event::new(K::Draw, 0).with_seat(ctl));
        return k;
    }
    let id = match ability & STEAL_MASK {
        MONARCH_STEAL_BASE => designation::MONARCH,
        INITIATIVE_STEAL_BASE => designation::INITIATIVE,
        _ => return 0,
    };
    let target = (ability & 7) as u8;
    if usize::from(target) >= n || left & (1 << target) != 0 {
        return 0;
    }
    let already = seats
        .get(usize::from(target))
        .is_some_and(|s| s.designations & (1 << id) != 0);
    // CR 727.5: taking the initiative again emits Designate again;
    // CR 726.3: becoming the monarch again does nothing.
    if already && id != designation::INITIATIVE {
        return 0;
    }
    let c = u32::from(id);
    if !already {
        for s in 0..n as u8 {
            if s != target
                && seats
                    .get(usize::from(s))
                    .is_some_and(|x| x.designations & (1 << id) != 0)
            {
                put(Event::new(K::Undesignate, 0).with_seat(s).with_c(c));
            }
        }
    }
    put(Event::new(K::Designate, 0).with_seat(target).with_c(c));
    k
}
