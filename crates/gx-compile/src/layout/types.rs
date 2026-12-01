//! Card type bits, 02-signature order.

/// Artifact.
pub const ARTIFACT: u16 = 1;
/// Battle.
pub const BATTLE: u16 = 1 << 1;
/// Creature.
pub const CREATURE: u16 = 1 << 3;
/// Enchantment.
pub const ENCHANTMENT: u16 = 1 << 5;
/// Instant.
pub const INSTANT: u16 = 1 << 6;
/// Land.
pub const LAND: u16 = 1 << 8;
/// Planeswalker.
pub const PLANESWALKER: u16 = 1 << 11;
/// Sorcery.
pub const SORCERY: u16 = 1 << 13;
