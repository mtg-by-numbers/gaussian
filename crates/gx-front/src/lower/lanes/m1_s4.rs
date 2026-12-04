//! `gx-front::lower::lanes::m1_s4`: the M1S-4 lane's lowering. The two
//! player prohibitions of a game end (CR 101.2, 104.3a, 104.2b) lower in
//! `lower::statics` (`scope`'s `Players` subject and `change`'s
//! `PlayerRule::Prohibit`), which is the lane file the shared lowering offers
//! for a static's subject and change; this file declares the parser kinds
//! those arms read so `lower::judge` accepts the release's two statics.

use super::Hooks;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "PlayerRule::Prohibit",
    "PlayerAction::LoseGame",
    "PlayerAction::WinGame",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks::NONE;
