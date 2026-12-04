//! `gx-front::lower::lanes::m1_thisway`: the CHUNK-m1thisway lane's lowering. Seam stub
//! (SEAM-M1): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.

use super::Hooks;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks::NONE;
