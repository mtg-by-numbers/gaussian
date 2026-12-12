//! Room abilities (CR 309.4, 309.5): "whenever a player moves their venture
//! marker into a room, that room's ability triggers", controlled by the
//! dungeon's owner, with the dungeon as its source (CR 309.4).
//!
//! The event is the `Designate` of the seat fact `ROOM` (`exec::venture` writes
//! it for room 1 and for every arrow). Phase 4 of a batch that holds such a row
//! pends the ability of the room the marker is on, as a compiled triggered
//! ability: its routine is the dungeon face's trigger `room` (a room with none
//! pends nothing). Only the seat that moved is named, so another seat's move
//! triggers nothing of this one's; a row that clears the marker pends nothing.
//!
//! Cost: a program with no dungeon pays one `Program::dungeons` call per batch.

use super::*;
use gx_state::facts::id;

/// Whether `rows` holds a write of some seat's room marker.
#[inline]
pub fn any(prog: &dyn Program, rows: &[Event]) -> bool {
    !prog.dungeons().is_empty()
        && rows
            .iter()
            .any(|ev| ev.event_kind() == Some(K::Designate) && ev.c() & 0xff == u32::from(id::ROOM))
}

/// The object of `seat`'s dungeon `card` in the command zone. With `shared` (an
/// engine point) the first of that card whoever owns it.
pub(crate) fn object_of<G: EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    card: u16,
    shared: bool,
) -> Option<u32> {
    let r = g.regions();
    let cmd = zone::command(r.n);
    let (i, s) = r
        .slots
        .iter()
        .enumerate()
        .find(|(_, s)| s.zone == cmd && s.card == card && (shared || s.owner() == seat))?;
    Some(
        ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        }
        .to_u32(),
    )
}

/// Pends the room ability of each seat that moved its marker into a room in
/// `rows` (module docs).
#[cold]
#[inline(never)]
pub fn pend_entered<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    (rows, batch): (&[Event], u16),
) -> Result<(), TrigError> {
    // Engine point (CR 309.4): every seat's room ability triggers on any move.
    let all = gx_state::mutant::on("room-triggers-every-seat");
    for ev in rows {
        if ev.event_kind() != Some(K::Designate) || ev.c() & 0xff != u32::from(id::ROOM) {
            continue;
        }
        let moved = ev.seat();
        for seat in (0..g.regions().n.min(8) as u8).filter(|&s| all || s == moved) {
            let Some(f) = g.regions().seat_facts.get(usize::from(seat)).copied() else {
                continue;
            };
            let Some(card) = f.dungeon.checked_sub(1) else {
                continue;
            };
            let Some(routine) = prog.trigger(card, 0, f.room).map(|t| t.effect.routine) else {
                continue;
            };
            let Some(source) = object_of(g, seat, card, false) else {
                continue;
            };
            // CR 309.4: the dungeon's abilities work only where it functions.
            let r = g.regions();
            let on = gx_state::store::resolve(r.slots, ObjRef::from_u32(source))
                .and_then(|si| r.slots.get(usize::from(si)))
                .is_some_and(|s| gx_view::emblem::functions(s, prog, r.n));
            if !on {
                continue;
            }
            let p = Pending {
                source,
                subject: 0,
                ability: routine,
                amount: 0,
                batch,
                source_lki: NO_LKI,
                subject_lki: NO_LKI,
                controller: seat,
                flags: pflag::PROGRAM,
                group_at: 0,
                reserve: 0,
            };
            let mut w = [0u16; TRIG_RECORD_WORDS];
            bytes_to_words(&pending_to_bytes(&p), &mut w);
            emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
        }
    }
    Ok(())
}
