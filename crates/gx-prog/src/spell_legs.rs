//! `gx-prog::spell_legs`: the recording sacrifice legs beside
//! [`crate::spell::leg::SACRIFICE_OTHER_POWER`] (CR 400.7j), numbered after
//! the [`crate::spell::leg`] kinds and kept here because that file is at its
//! line cap. The sacrificed object's power, toughness or mana value as it is
//! sacrificed becomes the ability's X; a leg that may take the source lets it
//! pay for itself unless its filter excludes it (CR 109.2).

/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] that may take the source (CR 400.7j).
pub const SACRIFICE_POWER: u8 = 24;
/// [`SACRIFICE_POWER`] recording toughness instead (CR 400.7j, 208.1).
pub const SACRIFICE_TOUGHNESS: u8 = 25;
/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] recording toughness instead.
pub const SACRIFICE_OTHER_TOUGHNESS: u8 = 26;
/// [`SACRIFICE_POWER`] recording mana value instead (CR 202.3).
pub const SACRIFICE_MANA_VALUE: u8 = 27;
