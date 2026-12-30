//! Coin-flip and die-roll replacement codes on `EventKind::Chance` (CR 705.3, 706.2a, 706.2b, 706.6).

pub use super::qual::{COIN as QUAL_COIN, DIE as QUAL_DIE};
use super::routine;
use gx_state::event::{Event, EventKind as K, Purpose};
use gx_state::store::d07_replacement::ReplEntry;

pub const CLASS_REROLL: u8 = 3;
pub const MODIFIED: u32 = 1 << 23;
pub const SUPERSEDED: u32 = 1 << 22;
/// In `c` of a coin's `Chance`: it was not called, so no player wins or loses the flip (CR 705.2).
pub const UNCALLED: u32 = 1 << 21;
/// The qualifier of a trigger on a coin flip won, above the purposes' own.
pub const HEARS_FLIP_WON: u8 = 7;
/// The qualifier of a trigger on a die rolled (CR 706.1).
pub const HEARS_DIE: u8 = Purpose::Die as u8 + 1;
pub const REROLL_ARG: u16 = 0xFFF;
/// Roll one additional die and ignore the lowest roll (CR 706.2b, 706.6).
pub const EXTRA_KEEP_HIGH_ARG: u16 = 0xFFE;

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
/// a real card has no such replacement yet, and its trigger does not need this). Feeds `Program::has_chance_rows`.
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
        && arg != EXTRA_KEEP_HIGH_ARG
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
    ev.with_c(ev.c() & UNCALLED | MODIFIED | (val & 0xFFFF))
}

/// Whether the player of the coin flip `ev` wins it (CR 705.2): they called it, always heads, and
/// heads, 0, is its result.
pub fn flip_won(ev: &Event) -> bool {
    let coin = ev.cause == Purpose::Coin as u8 && ev.c() & UNCALLED == 0;
    // Engine point (CR 705.2): wrong, a flip where only heads and tails count is won too.
    let coin =
        coin || gx_state::mutant::on("uncalled-flip-is-won") && ev.cause == Purpose::Coin as u8;
    // Engine point (CR 705.2): wrong, a flip that is lost is heard as won.
    coin && (result(ev) == 0 || gx_state::mutant::on("lost-flip-is-won"))
}
