//! `gx-prog::spell::seat`: which player a trigger's event must name, relative
//! to the ability's controller (CR 109.5): the player who draws, gains or
//! loses life, whose step it is, or who casts the spell.
//!
//! Bits 0 and 1 are the relation ([`RELATION`]); an attack row's higher bits
//! say which defender it waits for (CR 508.3a), and [`FIRST`] /
//! [`EACH_PLAYER`] how often it may fire (CR 508.3b to 508.3e).
//! `gx-core::trigger::program` reads the relation for an object event and
//! `gx-core::trigger::attack` the rest.

/// Any player.
pub const ANY: u8 = 0;
/// The ability's controller ("you").
pub const YOU: u8 = 1;
/// An opponent of the controller (CR 102.3: every other seat).
pub const OPPONENT: u8 = 2;
/// The controller of the object the source is attached to ("the upkeep
/// of enchanted creature's controller", CR 303.4, 603.2); a step row only.
pub const HOST_CONTROLLER: u8 = 3;
/// The player the source Aura is attached to ("the upkeep of enchanted
/// player", CR 303.4, 701.3a, 603.2); a step row only. It shares the relation
/// bits of [`HOST_CONTROLLER`] and sets bit 2, which no step row uses.
pub const HOST_PLAYER: u8 = HOST_CONTROLLER | (1 << 2);
/// The player the source chose as it entered ("the chosen player's upkeep", CR 607.2d, 603.2); a
/// step, draw or life row only, none of which reads bit 3 ([`WALKERS`], [`TO_MASK`]).
pub const CHOSEN_PLAYER: u8 = HOST_CONTROLLER | (1 << 3);
/// An attack row hears only an attack on the player its source Aura is attached
/// to ("whenever enchanted player is attacked", CR 508.3b, 303.4, 701.3a). It
/// is [`HOST_CONTROLLER`] in the relation bits, which no attack row reads, and
/// sets none of the defender bits.
pub const ENCHANTED_DEFENDER: u8 = HOST_CONTROLLER;
/// A damage row hears only damage to the player its source Aura is attached to ("deals damage to
/// enchanted player", CR 120.3, 303.4). No damage row is about a host's controller.
pub const ENCHANTED_RECIPIENT: u8 = HOST_CONTROLLER;
/// An attack row's defender is the ability's controller ("attacks you",
/// CR 508.3a); the low bits stay [`ANY`], which the object path reads.
pub const DEFENDER: u8 = 1 << 2;
/// The defender is also a planeswalker that player controls ("attacks you
/// or a planeswalker you control", CR 508.3a); set with [`DEFENDER`].
pub const WALKERS: u8 = 1 << 3;
/// An attack row triggers once per combat, for the first creature declared
/// that its other bits name ("whenever you attack", CR 508.3d;
/// "whenever you're attacked", CR 508.3b); every declared attacker is its
/// own event batch, so the row tests the combat table for an earlier one.
/// A `Blocks` row with it is heard for the first creature its blocker blocks
/// only ("whenever this creature blocks", CR 509.3a).
pub const FIRST: u8 = 1 << 4;
/// With [`FIRST`]: once for each defending player, and only an attack on a
/// player counts ("whenever you attack a player", CR 508.3e).
pub const EACH_PLAYER: u8 = 1 << 5;
/// On a `Blocks` row: the row's object is the attacker the declaration names,
/// not the blocker, and a creature put onto the battlefield blocking or made
/// to block by an effect counts too ("whenever this creature becomes blocked
/// by a creature": once for each creature that blocks it, CR 509.3d). The
/// trigger's subject stays the blocker ("that creature").
pub const ATTACKER_SIDE: u8 = 1 << 6;
/// On an `Attacks` row of a per-player batch ([`this::PER_PLAYER`](super::this::PER_PLAYER)),
/// beside [`WALKERS`] or alone: the defender is not the ability's controller, a
/// seat of an opponent or, with [`WALKERS`], a planeswalker one of them
/// controls (CR 508.3a). Shares its bit with [`ATTACKER_SIDE`] of a `Blocks`
/// row; no row is both.
pub const OTHERS: u8 = 1 << 6;
/// On a `Blocks` row without [`ATTACKER_SIDE`]: the trigger's subject ("that
/// creature") is the attacker the declaration names, not the blocker (CR
/// 509.3a, 603.2).
pub const ATTACKER_SUBJECT: u8 = 1 << 7;
/// The relation bits (bits 0 and 1), which [`FIRST`] and [`EACH_PLAYER`]
/// sit above: an object-event path reads the relation alone.
pub const RELATION: u8 = 0x03;
/// Shift for a `ControlChange` row's new-controller relation (bits 2 and 3;
/// disjoint from `Attacks` defender bits; CR 603.10d).
pub const TO_SHIFT: u8 = 2;
/// Mask for a `ControlChange` row's new-controller relation (bits 2 and 3).
pub const TO_MASK: u8 = RELATION << TO_SHIFT;
/// `ControlChange` new controller is the trigger's controller ("you gain control").
pub const TO_YOU: u8 = YOU << TO_SHIFT;
/// `ControlChange` new controller is an opponent of the trigger's controller.
pub const TO_OPPONENT: u8 = OPPONENT << TO_SHIFT;

/// Packs the `from` (prior controller) and `to` (new controller) relations of
/// a `ControlChange` trigger row (CR 603.10d).
pub const fn control(from: u8, to: u8) -> u8 {
    (from & RELATION) | ((to & RELATION) << TO_SHIFT)
}
