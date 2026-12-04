//! `gx-compile::routine::counter`: the counter ids the compiler writes, as
//! the state-based checks read them.
//!
//! The object ids are `gx-view::sba_cand::counter`'s (`±1/±1`, loyalty,
//! defense, stun, page) and the seat ids are `gx-state::event::counter`'s
//! (poison, rad, energy). `gx-compile` has no edge to either crate, so they
//! are restated here; `gx-bench`'s family test (`real_families.rs`
//! `counter_ids_agree`) holds the three lists equal.

/// +1/+1 (CR 122.1a).
pub const PLUS_ONE: u8 = 1;
/// -1/-1 (CR 122.1a).
pub const MINUS_ONE: u8 = 2;
/// Loyalty (CR 306.5b).
pub const LOYALTY: u8 = 3;
/// Defense (CR 310.4c).
pub const DEFENSE: u8 = 4;
/// Stun (CR 122.1d).
pub const STUN: u8 = 5;
/// Page (CR 122.1).
pub const PAGE: u8 = 6;
/// Lore (CR 122.1, 715.3). 7 to 9 are `gx-view`'s shield, finality and hone.
pub const LORE: u8 = 10;
/// Level (CR 122.1, 711.2).
pub const LEVEL: u8 = 11;
/// Charge (CR 122.1, 722.2).
pub const CHARGE: u8 = 12;
/// The object counter id of a counter kind (CR 122.1).
pub fn of(k: gx_ir::effect::Counter) -> u8 {
    use gx_ir::effect::Counter;
    match k {
        Counter::PlusOne => PLUS_ONE,
        Counter::MinusOne => MINUS_ONE,
        Counter::Stun => STUN,
        Counter::Page => PAGE,
        Counter::Lore => LORE,
        Counter::Level => LEVEL,
        Counter::Charge => CHARGE,
    }
}

/// Poison (CR 122.1f), a seat counter (`gx-state::event::counter`).
pub const SEAT_POISON: u8 = 1;
/// Rad (CR 122.1i), a seat counter.
pub const SEAT_RAD: u8 = 2;
/// Energy (CR 122.1g), a seat counter.
pub const SEAT_ENERGY: u8 = 3;
