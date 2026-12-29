//! `gx-ir::secret`: what players choose secretly, and what is read of it once all are revealed (CR 101.4).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::PlayerRef;

/// A step of a secret choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Secret {
    /// The player chooses a number from the first to the second (CR 107.1, 608.2d). Until [`Secret::Reveal`] the
    /// others know that they have chosen, not what.
    Number(PlayerRef, u8, u8),
    /// Every choice of this resolution is revealed, all at once.
    Reveal,
}

/// A number read of the revealed choices; a player who made none has 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Answer {
    /// What the player chose.
    Of(PlayerRef),
    /// The highest of all, those of players who have left since among them.
    Highest,
    /// The lowest of all, likewise.
    Lowest,
}
