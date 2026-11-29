//! `gx-ir::ability`: the typed IR: abilities (CR 113).
//!
//! The ability kinds lowered so far: keywords (CR 702), a spell's ability
//! (CR 113.3a), and activated abilities with their costs (CR 113.3b,
//! 602.1). A land's intrinsic mana ability (CR 305.6) is an ordinary
//! activated ability here. A presentation label (an ability word, CR
//! 207.2c) has no rules meaning and is not kept.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::Cost;
use crate::effect::Body;
use crate::keyword::Keyword;

/// Timing limits of an activated ability (CR 602.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Limits {
    /// Only as a sorcery (CR 602.5d).
    pub sorcery: bool,
    /// Only once each turn (CR 602.5b).
    pub once_each_turn: bool,
}

/// One ability of a face.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    /// A keyword (CR 702).
    Keyword(Keyword),
    /// The spell ability of an instant or sorcery (CR 113.3a).
    Spell(Body),
    /// An activated ability (CR 602.1): cost, then effect.
    Activated {
        /// Its cost (CR 602.1a).
        cost: Cost,
        /// Its limits (CR 602.5).
        limits: Limits,
        /// Its targets and effects.
        body: Body,
    },
}
