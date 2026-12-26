//! The value fields a replacement routine reads and writes: a row's amount
//! (damage, life or counters) and the zone a redirect sends a moved object to
//! (07 "Algorithms"; CR 614.1, 615.1).

use super::slot_of;
use gx_state::event::emit::pile::with_orig_dest;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, Cause, Pos, pack_dest};

/// The amount field of a row: damage, life, counters.
pub(super) fn amount(ev: &Event) -> u32 {
    match ev.event_kind() {
        Some(K::MarkDamage | K::DamageDealt) => ev.c(),
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::AddCounters | K::RemoveCounters) => ev.c() >> 8,
        _ => 0,
    }
}

/// A `PREVENT` argument that prevents half of the damage, rounded up (CR 615.1).
pub(super) use gx_view::repl_index::routine::HALF_UP;

const _: () = assert!(
    gx_view::repl_index::routine::ZONE_BATTLEFIELD == crate::exec::zone_code::BATTLEFIELD as u16
        && gx_view::repl_index::routine::ZONE_EXILE == crate::exec::zone_code::EXILE as u16
);

/// What is left of `n` damage when half of it, rounded up, is prevented.
pub(super) fn half_left(n: u32) -> u32 {
    // Wrong engine (scenario mutant `PreventHalfRoundedDown`): the prevented half rounds down.
    if gx_state::mutant::on("prevent-half-rounded-down") {
        n - n / 2
    } else {
        n / 2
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

/// `ev` redirected to zone `to`, on top. A pile (a melded or merged permanent)
/// sent to the command zone keeps the destination it had, for the components
/// that are not commanders (CR 903.9b, 903.9c).
pub(super) fn redirected<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, to: u8) -> Event {
    let dest = pack_dest(to, Pos::Top);
    // CR 121.1, 903.9b: the card a draw would put into the hand.
    if ev.event_kind() == Some(K::Draw) {
        return Event::zone_move(ev.batch, ev.a, dest, Cause::Effect);
    }
    let out = ev.with_c(dest);
    let pile = slot_of(g, ev.a)
        .and_then(|si| g.regions().slots.get(si).map(|s| s.pile != 0))
        .unwrap_or(false);
    if pile
        && ev.event_kind() == Some(K::ZoneMove)
        && zone::kind(to, g.regions().n) == zone::ZoneKind::Command
    {
        out.with_b(with_orig_dest(ev.b, ev.c()))
    } else {
        out
    }
}

/// What a redirect makes of `ev`: no card is drawn when the drawn card moves
/// elsewhere instead (CR 121.1, 903.9b); any other move is the same event.
pub(super) fn redirect_result(ev: &Event) -> u8 {
    if ev.event_kind() == Some(K::Draw) {
        super::result::INSTEAD
    } else {
        super::result::MODIFIED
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
