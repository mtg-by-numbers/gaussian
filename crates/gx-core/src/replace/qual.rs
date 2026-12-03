//! `gx-core::replace::qual`: the qualifier row test of the probe (07
//! "Algorithms": `qual_test`; CR 614.4, 615.1).

use super::{slot_of, unpack_dest};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone;
use gx_view::repl_index::qual;

/// Whether `ev` passes entry `e`'s qualifier row: cause, from-zone and
/// to-zone masks for a `ZoneMove`, the cause alone otherwise, and a kind's
/// own row ([`qual::COMBAT`]: the row's combat-damage flag).
pub(super) fn qual_ok<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    if e.qualifier == qual::ANY {
        return true;
    }
    if ev.event_kind() != Some(K::ZoneMove) {
        if e.qualifier == qual::COMBAT {
            return ev.event_kind() == Some(K::DamageDealt)
                && ev.flags() & gx_state::event::emit::DEALT_COMBAT != 0;
        }
        let cause = 1u32.checked_shl(ev.cause.into()).unwrap_or(0);
        return qual::row(e.qualifier).is_some_and(|r| r.causes & cause != 0);
    }
    let from = slot_of(g, ev.a).map_or(zone::NONE, |si| {
        g.regions().slots.get(si).map_or(zone::NONE, |s| s.zone)
    });
    let n = g.regions().n;
    let (fk, tk) = (zone::kind(from, n), zone::kind(unpack_dest(ev.c()).0, n));
    qual::test(e.qualifier, ev.cause, fk, tk)
}
