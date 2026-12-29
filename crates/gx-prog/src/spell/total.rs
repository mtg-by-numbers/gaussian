//! What the targets of one word must be together (`Program::target_totals`; CR 601.2c): their total
//! of one characteristic is bounded, or it is the same or different for all of them.

/// Characteristic a [`TargetTotal`] is about (CR 601.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TotalProp {
    /// Mana value (CR 202.3).
    ManaValue,
    /// Power (CR 208.1; signed per CR 107.1b).
    Power,
    /// Toughness (CR 208.1), compared and never summed.
    Toughness,
    /// Names (CR 201.2b), compared and never summed.
    Name,
    /// The player who controls it (CR 109.4), compared and never summed.
    Controller,
}

/// What a [`TargetTotal`] asks: an upper bound (`sum <= cap`), or a comparison of each with each (CR 601.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TotalCap {
    /// Fixed cap written on the card.
    Fixed(u16),
    /// Announced X (spell/activated) or carried source cast X (triggered; CR 107.3a, 107.3m).
    CastX,
    /// No bound: "with different ...", no two of the targets the same in it (CR 201.2b).
    Apart,
    /// No bound: "with equal ...", all the targets the same in it.
    Alike,
}

/// The rule about one characteristic across a subset of target slots (CR 601.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TargetTotal {
    /// Bit `i` (`0..8`) is set for each target slot of the word.
    pub mask: u8,
    /// The characteristic.
    pub prop: TotalProp,
    /// What is asked of it.
    pub cap: TotalCap,
}
