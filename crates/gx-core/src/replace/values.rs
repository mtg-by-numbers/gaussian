//! The value fields a replacement routine reads and writes: a row's amount
//! (damage, life or counters) and the zone a redirect sends a moved object to
//! (07 "Algorithms"; CR 614.1, 615.1).

use super::slot_of;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;

/// The amount field of a row: damage, life, counters.
pub(super) fn amount(ev: &Event) -> u32 {
    match ev.event_kind() {
        Some(K::MarkDamage | K::DamageDealt) => ev.c(),
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::AddCounters | K::RemoveCounters) => ev.c() >> 8,
        _ => 0,
    }
}

pub(super) fn with_amount(ev: &Event, n: u32) -> Event {
    match ev.event_kind() {
        Some(K::MarkDamage | K::DamageDealt) => ev.with_c(n.min(0xFF_FFFF)),
        Some(K::GainLife | K::LoseLife) => ev.with_b(n),
        Some(K::AddCounters | K::RemoveCounters) => {
            ev.with_c((ev.c() & 0xFF) | (n.min(0xFFFF) << 8))
        }
        _ => *ev,
    }
}

/// The zone number of exec zone code `code` for the moved object's owner.
pub(super) fn redirect_zone<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, code: u16) -> Option<u8> {
    let si = slot_of(g, ev.a)?;
    let r = g.regions();
    let owner = r.slots.get(si)?.owner() as usize;
    let n = r.n;
    use crate::exec::zone_code as z;
    Some(match u8::try_from(code).ok()? {
        z::LIBRARY => zone::library(owner),
        z::HAND => zone::hand(owner),
        z::BATTLEFIELD => zone::battlefield(n),
        z::GRAVEYARD => zone::graveyard(owner),
        z::EXILE => zone::exile(n),
        z::COMMAND => zone::command(n),
        _ => return None,
    })
}
