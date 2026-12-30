//! `gx-ir::secret`: what players choose secretly, and what is read of it once all are revealed (CR 101.4).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{PlayerRef, PlayerSet};

/// A step of a secret choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Secret {
    /// The player chooses a number from the first to the second (CR 107.1, 608.2d). Until [`Secret::Reveal`] the
    /// others know that they have chosen, not what.
    Number(PlayerRef, u8, u8),
    /// `by` chooses one of `words` words for `of`, the first of them kept as the number 1 (CR 608.2d, 701.38b): `open`
    /// ones are known as soon as they are chosen (CR 101.4b), the others until [`Secret::Reveal`] to nobody else.
    Word {
        /// Who chooses.
        by: PlayerRef,
        /// The player whose word it is.
        of: PlayerRef,
        /// How many words there are.
        words: u8,
        /// Whether it is told at once.
        open: bool,
    },
    /// The player chooses one of the set (CR 701.38b), hidden like a number.
    Player(PlayerRef, PlayerSet),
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
    /// How many chose the word with this number.
    Times(u8),
    /// How many chose this player.
    ForPlayer(PlayerRef),
}

impl Secret {
    /// The step with `f` of each player it names.
    #[must_use]
    pub fn with(
        self,
        f: impl Fn(PlayerRef) -> PlayerRef,
        set: impl Fn(PlayerSet) -> PlayerSet,
    ) -> Self {
        match self {
            Self::Number(p, lo, hi) => Self::Number(f(p), lo, hi),
            Self::Word {
                by,
                of,
                words,
                open,
            } => Self::Word {
                by: f(by),
                of: f(of),
                words,
                open,
            },
            Self::Player(p, among) => Self::Player(f(p), set(among)),
            Self::Reveal => Self::Reveal,
        }
    }

    /// Who chooses; nobody at the reveal.
    pub const fn by(&self) -> Option<PlayerRef> {
        match self {
            Self::Number(p, ..) | Self::Word { by: p, .. } | Self::Player(p, _) => Some(*p),
            Self::Reveal => None,
        }
    }
}
