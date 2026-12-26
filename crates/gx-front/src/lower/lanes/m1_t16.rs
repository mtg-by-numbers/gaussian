//! `gx-front::lower::lanes::m1_t16`: retired M1T-16 lane stub. Its relation
//! lowering moved into `lower::filter::relation_of` (CR 109.5, 115.1, 603.2);
//! this file stays empty so frozen `lanes/ORDER` holds.

use super::Hooks;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: all unset.
pub const HOOKS: Hooks = Hooks::NONE;
