//! Coin-flip and die-roll replacement codes on `EventKind::Chance` (CR 705.3, 706.2a, 706.2b, 706.6).

use super::routine;
use gx_state::event::{Event, EventKind as K, Purpose};
use gx_state::store::d07_replacement::ReplEntry;

pub const QUAL_COIN: u8 = 11;
pub const QUAL_DIE: u8 = 10;
pub const CLASS_REROLL: u8 = 3;
pub const MODIFIED: u32 = 1 << 23;
pub const SUPERSEDED: u32 = 1 << 22;
pub const REROLL_ARG: u16 = 0xFFF;

/// The class a definition's entry is built with: the wrong engine of CR 706.2b swaps the reroll
/// class with the additions' (`die-add-before-reroll`), read once at the index build.
pub fn build_class(def: &super::ReplDef) -> u8 {
    if def.kind == K::Chance
        && def.qualifier == QUAL_DIE
        && gx_state::mutant::on("die-add-before-reroll")
    {
        match def.class {
            CLASS_REROLL => super::class::OTHER,
            super::class::OTHER => CLASS_REROLL,
            c => c,
        }
    } else {
        def.class
    }
}

/// Whether stub card `card` has a coin or die replacement or trigger (test card set only;
/// a real card never does yet). Feeds `Program::has_chance_rows`.
pub fn is_chance_card(card: u16) -> bool {
    super::stub::defs(card).iter().any(|d| d.kind == K::Chance)
        || crate::trig_index::stub::defs(card)
            .iter()
            .any(|d| d.kind == Some(K::Chance))
}

/// Encodes a die addition/subtraction with an optional generic mana cost (CR 706.2a, 706.2b).
pub const fn die_mod(delta: u16, sub: bool, mana_cost: u16) -> u16 {
    routine::code(
        routine::ADD,
        (delta & 0x3F) | if sub { 0x40 } else { 0 } | ((mana_cost & 0x1F) << 7),
    )
}

/// Generic mana cost carried by a die-modifier entry, or 0 for any other entry (CR 706.2a).
pub const fn mana_cost(e: &ReplEntry) -> u16 {
    let arg = routine::arg(e.routine);
    if e.kind == K::Chance.entry_byte()
        && e.qualifier == QUAL_DIE
        && routine::form(e.routine) == routine::ADD
        && arg != REROLL_ARG
    {
        (arg >> 7) & 0x1F
    } else {
        0
    }
}

/// Final coin or die result carried by a `Chance` event (natural when unmodified).
pub fn result(ev: &Event) -> u32 {
    if ev.c() & MODIFIED != 0 {
        i32::from((ev.c() & 0xFFFF) as i16) as u32
    } else if ev.cause == Purpose::Coin as u8 {
        ev.b
    } else {
        ev.b.saturating_add(1)
    }
}

/// Returns `ev` with its modified coin or die result written into `c`.
pub const fn with_result(ev: &Event, val: u32) -> Event {
    ev.with_c(MODIFIED | (val & 0xFFFF))
}
