//! `gx-state::event::emit::act_kind`: action ids carried in `EventKind::Act`'s
//! `cause` byte (03 catalogue).

/// A player manifested dread (CR 701.62b).
pub const MANIFEST_DREAD: u8 = 1;
/// The Ring tempted a player (CR 701.54d).
pub const RING_TEMPTS: u8 = 2;
/// Every blocker is declared (CR 509.1, 509.3e, 509.3g): one `Act` per
/// live attacking row, `a` the attacker's `ObjRef`, `c` the number of
/// creatures blocking it, `seat` the active seat, and `flags` bit 0 set
/// when the row is marked blocked (CR 509.1h), so 508.3f's "isn't
/// blocked" reads `c` 0 with that bit clear.
pub const BLOCKERS_DECLARED: u8 = 3;
/// A permanent becomes the target of a spell or ability (CR 115.1,
/// 603.2): one `Act` per targeted object once the targeting spell or
/// ability is put on the stack, `a` the object, `b` the stack object, `seat`
/// its controller.
pub const BECOMES_TARGET: u8 = 4;
