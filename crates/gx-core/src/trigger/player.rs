//! Player subject carried on a pending trigger row (D-M5; CR 603.2, 120.3;
//! [08-triggers.md](../../../../docs/hld/08-triggers.md)).

use super::{Match, group};
use crate::exec::SEAT_LIMIT;
use gx_state::event::{Event, EventKind as K, SEAT_NONE};
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::trig_index::flags;

/// Byte 0 of `Pending.reserve`: the event's player subject as `seat + 1`,
/// or `0` for none (D-M5, `08-pending.toml`).
///
/// Only a trigger entry firing once for one event carries a player subject;
/// a batch entry or continuation match writes `0`.
#[inline]
pub(super) fn subject_byte(e: &TrigEntry, ev: &Event, x: &Match) -> u16 {
    if ev.kind == K::ZoneMove as u8 {
        return 0;
    }
    subject_byte_slow(e, ev, x)
}

#[cold]
#[inline(never)]
fn subject_byte_slow(e: &TrigEntry, ev: &Event, x: &Match) -> u16 {
    if e.flags & flags::BATCH != 0 || x.ctl & group::BATCH_CONT != 0 {
        return 0;
    }
    match ev.event_kind() {
        Some(K::Draw | K::LoseLife | K::GainLife) => {
            let seat = ev.seat();
            if seat == SEAT_NONE {
                0
            } else {
                u16::from(seat) + 1
            }
        }
        Some(K::DamageDealt) if ev.b < SEAT_LIMIT => u8::try_from(ev.b)
            .ok()
            .and_then(|s| s.checked_add(1))
            .map_or(0, u16::from),
        _ => 0,
    }
}
