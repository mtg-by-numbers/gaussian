//! Coin-flip replacement codes on `EventKind::Chance` (CR 705.3).

use gx_state::event::{Event, EventKind as K, Purpose};

pub const QUAL_COIN: u8 = 11;
pub const MODIFIED: u32 = 1 << 23;

/// Whether stub card `card` has a coin replacement (test card set only; a real card never does
/// yet). Feeds `Program::has_chance_rows`.
pub fn is_chance_card(card: u16) -> bool {
    super::stub::defs(card).iter().any(|d| d.kind == K::Chance)
}

/// Final coin result carried by a `Chance` event (natural when unmodified).
pub fn result(ev: &Event) -> u32 {
    if ev.c() & MODIFIED != 0 {
        i32::from((ev.c() & 0xFFFF) as i16) as u32
    } else if ev.cause == Purpose::Coin as u8 {
        ev.b
    } else {
        ev.b.saturating_add(1)
    }
}

/// Returns `ev` with its modified coin result written into `c`.
pub const fn with_result(ev: &Event, val: u32) -> Event {
    ev.with_c(MODIFIED | (val & 0xFFFF))
}
