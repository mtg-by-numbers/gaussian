/// Every creature type (CR 205.3m, 702.73a): a subtype filter atom naming a
/// creature type holds, besides the cells ([`super::subtype::candidate`]).
pub const ALL_CREATURE_TYPES: u8 = 1;
/// Lost all abilities (layer 6).
pub const LOST_ALL: u8 = 2;
/// Face-down (not built).
pub const FACE_DOWN: u8 = 4;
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

/// The signature's spare byte, one rules effect per bit (CR 613.11).
pub mod spare {
    /// The object does not untap during its controller's untap step (CR 502.3).
    pub const CANT_UNTAP: u8 = 1;
    /// All creatures able to block the object do so (CR 509.1c).
    pub const MUST_BE_BLOCKED_BY_ALL: u8 = 2;
}
