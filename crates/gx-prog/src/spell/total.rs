//! Target-word total constraints (`Program::target_totals`; CR 601.2c).

/// Characteristic summed by a [`TargetTotal`] (CR 601.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TotalProp {
    /// Mana value (CR 202.3).
    ManaValue,
    /// Power (CR 208.1; signed per CR 107.1b).
    Power,
}

/// Upper bound of a [`TargetTotal`] (`sum <= cap`, CR 601.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TotalCap {
    /// Fixed cap written on the card.
    Fixed(u16),
    /// Announced X (spell/activated) or carried source cast X (triggered; CR 107.3a, 107.3m).
    CastX,
}

/// Cap on the sum of one characteristic across a subset of target slots (CR 601.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TargetTotal {
    /// Bit `i` (`0..8`) is set for each target slot in this sum.
    pub mask: u8,
    /// Characteristic summed.
    pub prop: TotalProp,
    /// Upper bound (`sum <= cap`).
    pub cap: TotalCap,
}
