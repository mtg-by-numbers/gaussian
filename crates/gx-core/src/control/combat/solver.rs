//! `gx-core::control::combat::solver`: requirement maximum and extendability tests.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).
//!
//! **Hook only.** Programs carry no combat check records yet (10 "Checks":
//! `AttackRequire`, `BlockForbid` and the rest come from `gx-compile`), so
//! every requirement maximum is 0 and, with no count, alone or bound checks,
//! every locally legal option is extendable (10 "Requirement maximum").
//! The min-cost flow over `Scratch`'s `FlowNode` and `FlowArc` rows lands
//! with the first check kind; the declare frames already ask these two
//! functions for every option they offer.

/// Whether attacking `target` (a seat, or `16 + slot`) with the creature in
/// `slot` still admits a declaration that reaches the requirement maximum
/// (CR 508.1c, 508.1d). With no check records, always.
pub const fn attack_extendable(_slot: u16, _target: u32) -> bool {
    true
}

/// Whether blocking the attacker in combatant row `row` with the creature in
/// `slot` still admits a declaration that reaches the requirement maximum
/// (CR 509.1b, 509.1c). With no check records, always.
pub const fn block_extendable(_slot: u16, _row: u32) -> bool {
    true
}
