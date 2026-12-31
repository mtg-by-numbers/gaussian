//! The value fields a replacement routine reads and writes: a row's amount
//! (damage, life or counters) and the zone a redirect sends a moved object to
//! (07 "Algorithms"; CR 614.1, 615.1).

use super::{counters, damage_amount, slot_of, then, then_from};
use gx_state::event::emit::pile::with_orig_dest;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::repl_index::{less, routine};

/// The amount field of a row: damage, life, counters.
pub(super) fn amount(ev: &Event) -> u32 {
    match ev.event_kind() {
        Some(K::MarkDamage | K::DamageDealt) => ev.c(),
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::AddCounters | K::RemoveCounters) => ev.c() >> 8,
        // How many cards a player is about to scry or to draw.
        Some(K::Act) if super::drawn::is_about_to(ev) => ev.c() >> 8,
        _ => 0,
    }
}

const _: () = assert!(
    routine::ZONE_BATTLEFIELD == crate::exec::zone_code::BATTLEFIELD as u16
        && routine::ZONE_HAND == crate::exec::zone_code::HAND as u16
        && routine::ZONE_EXILE == crate::exec::zone_code::EXILE as u16
        && routine::ZONE_JUNKYARD == crate::exec::zone_code::JUNKYARD as u16
);

/// What a [`routine::PREVENT`] row of argument `arg` leaves of `n` damage
/// (CR 615.1, 615.1a, 615.10).
fn unprevented(n: u32, arg: u16) -> u32 {
    // Engine point (CR 615.10): a fixed amount prevents the whole event.
    if arg == routine::ALL || gx_state::mutant::on("prevent-amount-whole") {
        0
    } else if arg == routine::HALF_UP {
        // "Prevent half that damage, rounded up": the rest is rounded down.
        // Wrong engine (scenario mutant `PreventHalfRoundedDown`): the prevented half rounds down.
        if gx_state::mutant::on("prevent-half-rounded-down") {
            n - n / 2
        } else {
            n / 2
        }
    } else if arg == routine::HALF_DOWN {
        // The prevented half is rounded down, so the rest is rounded up.
        // Wrong engine (scenario mutant `PreventHalfRoundedUp`): the prevented half rounds up.
        if gx_state::mutant::on("prevent-half-rounded-up") {
            n / 2
        } else {
            n - n / 2
        }
    } else {
        // Engine point (CR 615.1): the last point is never prevented.
        let left = n.saturating_sub(u32::from(arg));
        if gx_state::mutant::on("prevent-keeps-one") {
            left.max(1)
        } else {
            left
        }
    }
}

/// `n` plus `arg` for event kind `k` (CR 614.1, 119.10).
fn added(k: K, n: u32, arg: u16) -> u32 {
    // Engine points: "plus N" adds one (CR 614.1); a would-gain replacement applies twice (CR 119.10).
    let by = if gx_state::mutant::on("plus-adds-one") {
        1
    } else if gx_state::mutant::on("gain-replacement-twice") && k == K::GainLife {
        2 * u32::from(arg)
    } else {
        u32::from(arg)
    };
    n.saturating_add(by)
}

/// What the entry routine `id` makes of the amount `n` of an event of kind `k`
/// (CR 614.1a, 615.1, 119.10). `None` when it is no arithmetic on the amount: the event is
/// replaced or moved whole, a rider follows the prevention (CR 615.5), or a shield keeps its own count.
/// More or fewer counters are `put_counters::changed`'s, which packs them.
pub(super) fn amount_after(k: K, id: u16, n: u32) -> Option<u32> {
    let arg = routine::arg(id);
    match routine::form(id) {
        routine::MULTIPLY | routine::ADD if k == K::AddCounters => None,
        routine::MULTIPLY | routine::ADD if k == K::DamageDealt && arg & less::LESS != 0 => {
            // Engine point (CR 614.1a): the reduction is not applied.
            let off = gx_state::mutant::on("damage-not-lessened");
            less::left(id, n).map(|left| if off { n } else { left })
        }
        routine::PREVENT
            if counters::is_rider(id)
                || then::is_then(id)
                || then_from::is_from(id)
                || super::body::is_body(id) =>
        {
            None
        }
        routine::PREVENT => Some(match routine::all_but(id) {
            // Engine point (CR 615.1): "all but" is read as "up to".
            Some(k) if gx_state::mutant::on("all-but-prevented") => n.saturating_sub(u32::from(k)),
            Some(k) => n.min(u32::from(k)),
            None => unprevented(n, arg),
        }),
        routine::MULTIPLY => Some(damage_amount::scaled(n, u32::from(arg))),
        routine::ADD => Some(added(k, n, arg)),
        _ => None,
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
        z::JUNKYARD => zone::junkyard(owner),
        _ => return None,
    })
}
