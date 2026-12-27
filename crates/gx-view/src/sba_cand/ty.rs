/// Battle.
pub const BATTLE: u16 = 1 << 1;
/// Conspiracy (CR 315.1).
pub const CONSPIRACY: u16 = 1 << 2;
/// Dungeon (CR 309.1).
pub const DUNGEON: u16 = 1 << 4;
/// Enchantment.
pub const ENCHANTMENT: u16 = 1 << 5;
/// Creature.
pub const CREATURE: u16 = 1 << 3;
/// Planeswalker.
pub const PLANESWALKER: u16 = 1 << 11;
/// Every permanent card type: artifact, battle, creature, enchantment,
/// land, planeswalker (CR 110.4).
pub const PERMANENT: u16 = 1 | 1 << 1 | 1 << 3 | 1 << 5 | 1 << 8 | 1 << 11;
/// Legendary, in the signature's supertype byte.
pub const LEGENDARY: u8 = 1 << 1;
/// Basic, in the signature's supertype byte (CR 205.4a): a basic land.
pub const BASIC: u8 = 1 << 0;
/// World, in the signature's supertype byte (CR 205.4f).
pub const WORLD: u8 = 1 << 4;
