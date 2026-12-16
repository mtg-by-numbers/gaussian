/// Every creature type (CR 205.3m, 702.73a): a subtype filter atom naming a
/// creature type holds, besides the cells ([`super::subtype::candidate`]).
pub const ALL_CREATURE_TYPES: u8 = 1;
/// Lost all abilities (layer 4 CR 305.7 or layer 6 CR 613.1f): printed
/// abilities are gone.
pub const LOST_ALL: u8 = 2;
/// Lost all abilities in layer 6 (`Op::RemoveAll`, CR 613.1f): also removes
/// intrinsic basic-land mana abilities granted in layer 4 (CR 305.6, 305.7).
pub const LOST_LAYER6: u8 = 4;
/// The entry's subtype cells hold its set: a layer-4 part changed it
/// (CR 613.1d); otherwise the face's cells in the program apply.
pub const SUBTYPES: u8 = 8;
/// Rules effects (CR 613.11): the object can't attack (CR 508.1c).
pub const CANT_ATTACK: u8 = 16;
/// Rules effects: the object can't block (CR 509.1b).
pub const CANT_BLOCK: u8 = 32;
/// Rules effects: the object can't be blocked (CR 509.1b).
pub const CANT_BE_BLOCKED: u8 = 64;
/// Rules effects: the object attacks each combat if able (CR 508.1d). A rule
/// part that also holds `p == 1` is a goad (CR 701.15b): see `gx-core`'s
/// `combat::require`.
pub const MUST_ATTACK: u8 = 128;
/// The rule bits' shift from an [`super::Op::Rule`] part's `arg`.
pub const RULE_SHIFT: u32 = 4;
/// The bits an [`super::Op::Rule`] part sets.
pub const RULE_BITS: u8 = CANT_ATTACK | CANT_BLOCK | CANT_BE_BLOCKED | MUST_ATTACK;
/// The bit of an [`super::Op::Rule`] part's `arg` that names the signature's
/// spare byte rather than the flags byte.
pub const RULE_SPARE_SHIFT: u32 = 4;
/// A live rules-only effect's scope restricts to permanents controlled by the
/// seat in `CeRecord.regs[2]` (CR 611.2c, 109.5, 115.1); rides in `Part.arg`
/// above the 12 rule and spare bits.
pub const RULE_LIVE_SEAT: u16 = 1 << 12;
/// A live rules-only effect's scope excludes the object in `CeRecord.regs[0..2]`
/// (CR 611.2c, 400.7); rides in `Part.arg` above the 12 rule and spare bits.
pub const RULE_LIVE_EXCLUDE: u16 = 1 << 13;

/// The signature's spare byte, one rules effect per bit (CR 613.11).
pub mod spare {
    /// The object does not untap during its controller's untap step (CR 502.3).
    pub const CANT_UNTAP: u8 = 1;
    /// An effect says all creatures able to block the object do so (CR 509.1c).
    pub const BLOCKED_BY_ALL: u8 = 2;
    /// An effect says the object must be blocked if able (CR 509.1c).
    pub const BE_BLOCKED: u8 = 4;
    /// The block requirements an effect sets on an attacker (CR 509.1c).
    pub const BLOCK_REQS: u8 = BLOCKED_BY_ALL | BE_BLOCKED;
    /// The object may attack although it has defender (CR 702.3b, 508.1a).
    pub const IGNORE_DEFENDER: u8 = 8;
    /// The object assigns combat damage by its toughness (CR 510.1c).
    pub const TOUGHNESS_DAMAGE: u8 = 16;
    /// An effect says the object attacks a named player if able (CR 508.1d).
    pub const ATTACK_PLAYER: u8 = 32;
    /// The object's activated abilities can't be activated (CR 701.35a).
    pub const CANT_ACTIVATE: u8 = 64;
    /// The object crews Vehicles as though its power were [`CREW_BONUS_POWER`] greater
    /// (CR 702.122a).
    pub const CREW_BONUS: u8 = 128;
    /// How much greater its power counts for crewing.
    pub const CREW_BONUS_POWER: i32 = 2;
    /// The bits an [`crate::chars::Op::Rule`] part may set.
    pub const ALL: u8 = CANT_UNTAP
        | BLOCK_REQS
        | IGNORE_DEFENDER
        | TOUGHNESS_DAMAGE
        | ATTACK_PLAYER
        | CANT_ACTIVATE
        | CREW_BONUS;
}
